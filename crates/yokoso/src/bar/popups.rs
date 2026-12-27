//! Popup lifecycle, media popup sync, and popup input routing for `Bar`.

use std::time::Duration;

use yokoso_ui::{
    Rect,
    app::{OutputId, Ui},
    calloop::timer::{TimeoutAction, Timer},
    input::Input,
};

use super::{Bar, Message, Msg, Place, calendar, control, history, media, popup, system, units, weather};
use crate::{mpris, sni};

/// Built-in bar part keys mapped to their right-click context menu label and
/// target settings page or key (`yokoso settings <target>`).
const MODULE_SETTINGS: &[(&str, &str, &str)] = &[
    ("clock", "Clock settings\u{2026}", "bar.clock.format"),
    ("workspaces", "Workspaces settings\u{2026}", "bar.workspaces.apps"),
    ("media", "Media settings\u{2026}", "bar.media.max_chars"),
    ("sound", "Sound settings\u{2026}", "bar.sound.label"),
    ("network", "Network settings\u{2026}", "bar.network.label"),
    ("battery", "Battery settings\u{2026}", "bar.battery.label"),
    ("tray", "Tray settings\u{2026}", "bar.tray.drawer"),
    ("privacy", "Privacy settings\u{2026}", "bar.privacy.on_click"),
    ("notifications", "Notification settings\u{2026}", "notifications"),
    ("clipboard", "Clipboard settings\u{2026}", "clipboard"),
    ("control", "Control center settings\u{2026}", "control"),
    ("launcher", "Launcher settings\u{2026}", "launcher"),
    ("session", "Session settings\u{2026}", "session"),
    ("power", "Power & idle settings\u{2026}", "lock"),
    ("weather", "Weather settings\u{2026}", "bar.weather.unit"),
];

impl Bar {
    /// The bar's own right-click menu at `(x, y)` on `output`, offering a
    /// direct jump to the clicked module's settings section plus Bar settings.
    pub(super) fn bar_menu(&mut self, ui: &mut Ui<Self>, output: OutputId, x: f32, y: f32) {
        let Some(bar) = self.bar_on_screen(output) else {
            return;
        };
        let Some((ox, oy)) = self.bar_surface_origin(output) else {
            return;
        };
        let hit = self.surfaces.get(&Place::Screen(output)).and_then(|surface| {
            MODULE_SETTINGS.iter().find_map(|&(part, label, target)| {
                surface
                    .tree
                    .rect_of(part)
                    .filter(|rect| rect.contains(x, y))
                    .map(|_| (label, target))
            })
        });
        self.menu_here = Some(if self.config.bar.position.is_vertical() {
            Rect::new(bar.x, oy + y, bar.w, 1.0)
        } else {
            Rect::new(ox + x, bar.y, 1.0, bar.h)
        });
        let mut entries = Vec::new();
        self.bar_menu_targets.clear();
        if let Some((label, target)) = hit {
            entries.push(sni::Entry {
                id: 1,
                label: label.into(),
                enabled: true,
                separator: false,
                toggle: None,
                submenu: false,
            });
            self.bar_menu_targets.push(target);
        }
        entries.push(sni::Entry {
            id: (entries.len() + 1) as i32,
            label: "Bar settings\u{2026}".into(),
            enabled: true,
            separator: false,
            toggle: None,
            submenu: false,
        });
        self.bar_menu_targets.push("bar");
        self.show(
            ui,
            output,
            popup::Shows::Menu {
                address: String::new(),
                parent: 0,
                entries,
                trail: Vec::new(),
            },
        );
    }

    /// Initial `(width, height)` for `shows`. The height is refined to the
    /// measured natural height in `Panel::fit_height` before layout.
    pub(super) fn panel_size(&self, shows: &popup::Shows) -> (f32, f32) {
        const INITIAL_HEIGHT: f32 = 240.0;
        match shows {
            popup::Shows::Calendar { .. } => (calendar::width(self.config.bar.clock.week_numbers), calendar::HEIGHT),
            popup::Shows::Media => (media::WIDTH, INITIAL_HEIGHT),
            popup::Shows::Menu { .. } => (popup::MENU_WIDTH, INITIAL_HEIGHT),
            popup::Shows::History => (history::WIDTH, INITIAL_HEIGHT),
            popup::Shows::Units => (units::WIDTH, INITIAL_HEIGHT),
            popup::Shows::System => (system::WIDTH, INITIAL_HEIGHT),
            popup::Shows::Weather => (weather::WIDTH, INITIAL_HEIGHT),
            popup::Shows::Control { .. } => (control::width(self), INITIAL_HEIGHT),
        }
    }

    pub(super) fn active_media(&self) -> Option<&mpris::Playing> {
        if let Some(selected) = &self.media_selected
            && let Some(player) = self.media_players.iter().find(|p| p.name == *selected)
        {
            return Some(player);
        }
        self.media.as_ref()
    }

    pub(super) fn sync_media_art(&mut self, ui: &mut Ui<Self>) {
        let Some(url) = self.active_media().map(|p| p.art_url.clone()).filter(|u| !u.is_empty()) else {
            self.media_art = None;
            return;
        };
        if self.media_art.as_ref().is_some_and(|(cached, _)| *cached == url) {
            return;
        }
        self.media_art = Some((url.clone(), None));
        let sender = ui.sender();
        media::load_art(url, move |url, pic| {
            let _ = sender.send(Message::MediaArt(url, pic));
        });
    }

    pub(super) fn sync_media_tick(&mut self, ui: &mut Ui<Self>) {
        let needs_tick = self
            .popup
            .as_ref()
            .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media))
            && self
                .active_media()
                .is_some_and(|p| p.playing && p.length_us.is_some_and(|len| len > 0));
        if !needs_tick {
            if let Some(token) = self.media_tick.take() {
                ui.handle().remove(token);
            }
            return;
        }
        if self.media_tick.is_some() {
            return;
        }
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
                let keep = app
                    .shell
                    .popup
                    .as_ref()
                    .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media))
                    && app
                        .shell
                        .active_media()
                        .is_some_and(|p| p.playing && p.length_us.is_some_and(|len| len > 0));
                if !keep {
                    app.shell.media_tick = None;
                    return TimeoutAction::Drop;
                }
                if let Some(open) = &mut app.shell.popup {
                    open.stale = true;
                    app.ui.dirty(Place::Popup(open.output));
                }
                TimeoutAction::ToDuration(Duration::from_secs(1))
            })
        {
            self.media_tick = Some(token);
        }
    }

    pub(super) fn refresh_media_popup(&mut self, ui: &mut Ui<Self>) {
        let open_output = self
            .popup
            .as_ref()
            .filter(|open| open.panel.open && matches!(open.shows, popup::Shows::Media))
            .map(|open| open.output);
        let Some(output) = open_output else {
            self.sync_media_tick(ui);
            return;
        };
        if self.active_media().is_none() {
            self.close(ui);
            return;
        }
        self.sync_media_art(ui);
        if let Some(open) = &mut self.popup {
            open.stale = true;
            ui.dirty(Place::Popup(output));
        }
        self.sync_media_tick(ui);
    }

    /// Opens a panel showing `shows` on `output`, grown from its part: in
    /// place of another open one; the same one again closes it.
    pub(super) fn show(&mut self, ui: &mut Ui<Self>, output: OutputId, shows: popup::Shows) {
        let Some(button) = self.part_on_screen(output, &shows.part()) else {
            return;
        };
        let (Some(bar), Some((_, width, height))) =
            (self.bar_on_screen(output), self.screens.borrow().get(&output).cloned())
        else {
            return;
        };
        let edge = self.config.bar.position;
        let to = popup::place(
            button,
            self.panel_size(&shows),
            (width, height),
            bar,
            edge,
            self.config.bar.margin,
        );
        // What it grows out of and goes back into, as the config has it.
        let button = popup::origin(self.config.bar.panels, button, to, edge);
        let bounds = popup::tight_box(button.union(&to), (width, height));
        match &mut self.popup {
            Some(open)
                if open.output == output && open.panel.open && open.shows.same(&shows) && open.shows == shows =>
            {
                self.close(ui);
                return;
            }
            Some(open) if open.output == output => {
                // The same panel showing something else stays in its tight box;
                // a different panel opens cleanly from its own bar button.
                if !open.shows.same(&shows) || !open.panel.open {
                    let mut panel = crate::panel::Panel::default();
                    panel.toggle(button, to);
                    open.panel = panel;
                } else {
                    open.panel.retarget(open.button, to);
                }
                open.button = button;
                open.bounds = bounds;
                open.shows = shows;
                open.stale = true;
                self.last_damage.remove(&Place::Popup(output));
                ui.refresh_surfaces();
            }
            _ => {
                let mut panel = crate::panel::Panel::default();
                panel.toggle(button, to);
                self.popup = Some(popup::Popup {
                    output,
                    shows,
                    panel,
                    button,
                    bounds,
                    stale: true,
                    pointer: None,
                    on_bar: false,
                });
                self.last_damage.remove(&Place::Popup(output));
                ui.refresh_surfaces();
            }
        }
        ui.dirty(Place::Popup(output));
        if self.config.bar.auto_hide {
            self.reveal_bar(ui, output, true);
        }
        self.changed(ui);
    }

    /// Closes the open panel back into its part; its layer goes once it has.
    pub(super) fn close(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.media_tick.take() {
            ui.handle().remove(token);
        }
        let closing_tray_menu = self
            .popup
            .as_ref()
            .is_some_and(|open| matches!(&open.shows, popup::Shows::Menu { address, .. } if !address.is_empty()));
        if closing_tray_menu {
            self.ask_tray(sni::Ask::MenuClose);
        }
        let Some(open) = &mut self.popup else { return };
        let output = open.output;
        if open.panel.open {
            let to = open.panel.content_rect();
            open.panel.toggle(open.button, to);
        }
        let place = Place::Popup(output);
        self.generation += 1;
        ui.refresh_surfaces();
        ui.dirty_all();
        ui.dirty(place);
        if self.config.bar.auto_hide && !self.auto_hide_hover.contains(&output) {
            self.schedule_auto_hide(ui, output);
        }
        let _ = ui.handle().insert_source(
            Timer::from_duration(Duration::from_millis(50)),
            move |_, _, app| match &app.shell.popup {
                Some(open) if !open.panel.open && open.panel.visible() => {
                    TimeoutAction::ToDuration(Duration::from_millis(50))
                }
                Some(open) if !open.panel.open => {
                    app.shell.popup = None;
                    app.shell.last_damage.remove(&place);
                    app.ui.refresh_surfaces();
                    app.ui.dirty_all();
                    TimeoutAction::Drop
                }
                _ => TimeoutAction::Drop,
            },
        );
    }

    pub(super) fn popup_input(&mut self, ui: &mut Ui<Self>, output: OutputId, input: &Input) {
        let layer = Place::Popup(output);
        let beneath = Place::Screen(output);
        let Some(bar) = self.bar_on_screen(output) else { return };
        let Some(open) = &mut self.popup else { return };
        let shifted = popup::shifted(input, -open.bounds.x, -open.bounds.y);
        let input = &shifted;
        if let Some(at) = popup::at(input) {
            open.pointer = Some(at);
        }
        if matches!(input, Input::PointerLeave) {
            open.pointer = None;
        }
        let at = open.pointer;
        let over_bar = at.is_some_and(|(x, y)| bar.contains(x, y));
        let over_panel = at.is_some_and(|(x, y)| open.panel.open && open.panel.shape().contains(x, y));
        let mut messages = Vec::new();
        if matches!(
            input,
            Input::Key(_) | Input::KeyboardEnter | Input::KeyboardLeave | Input::Paste(_)
        ) {
            let response = open.panel.tree.input(input);
            if response.redraw {
                ui.dirty(layer);
            }
            if response.escaped {
                if let Some(back) = open.shows.back() {
                    messages.push(back);
                } else {
                    self.close(ui);
                    return;
                }
            }
            messages.extend(response.messages);
        } else if open.panel.tree.held() {
            // Something held in the panel (a slider, a scrollbar, a drag) keeps
            // the pointer even past the panel's edge, and letting go outside
            // does not close the panel.
            let response = open.panel.tree.input(input);
            if response.redraw {
                ui.dirty(layer);
            }
            if let Some(wake) = response.wake {
                ui.wake_after(layer, wake);
            }
            messages.extend(response.messages);
        } else if over_bar {
            if !open.on_bar {
                open.on_bar = true;
                open.panel.tree.input(&Input::PointerLeave);
                ui.dirty(layer);
            }
            let hovering = matches!(input, Input::PointerMove { .. } | Input::PointerEnter { .. });
            let origin = self.bar_surface_origin(output);
            if let (Some((ox, oy)), Some(surface)) = (origin, self.surfaces.get_mut(&beneath)) {
                let response = surface.tree.input(&popup::shifted(input, ox, oy));
                if response.redraw {
                    ui.dirty(beneath);
                }
                if let Some(wake) = response.wake {
                    ui.wake_after(beneath, wake);
                }
                messages.extend(response.messages);
            }
            // With a panel open, the pointer on another part with one opens
            // that one in its place.
            if hovering
                && self.config.bar.hover_switch
                && let Some((x, y)) = at
            {
                messages.extend(self.switch_to(output, x, y));
            }
        } else {
            if open.on_bar {
                open.on_bar = false;
                if let Some(surface) = self.surfaces.get_mut(&beneath) {
                    surface.tree.input(&Input::PointerLeave);
                    ui.dirty(beneath);
                }
            }
            let Some(open) = &mut self.popup else { return };
            if over_panel || !matches!(input, Input::Press { .. }) {
                let response = open
                    .panel
                    .tree
                    .input(if over_panel { input } else { &Input::PointerLeave });
                if response.redraw {
                    ui.dirty(layer);
                }
                if let Some(wake) = response.wake {
                    ui.wake_after(layer, wake);
                }
                messages.extend(response.messages);
            } else {
                self.close(ui);
                return;
            }
        }
        for message in &messages {
            self.act(ui, layer, message);
        }
    }

    /// With a panel open, what the pointer at `x`, `y` on the bar opens in
    /// its place, if it is on another part with a panel.
    pub(super) fn switch_to(&self, output: OutputId, x: f32, y: f32) -> Option<Msg> {
        let open = self.popup.as_ref().filter(|open| open.panel.open)?;
        let over = |key: &str| self.part_on_screen(output, key).is_some_and(|rect| rect.contains(x, y));
        if over("clock") {
            return (!matches!(open.shows, popup::Shows::Calendar { .. })).then_some(Msg::Calendar);
        }
        if over("media") {
            return (!matches!(open.shows, popup::Shows::Media)).then_some(Msg::MediaPopup);
        }
        if over("notifications") {
            return (!matches!(open.shows, popup::Shows::History)).then_some(Msg::History);
        }
        if over("units") {
            return (!matches!(open.shows, popup::Shows::Units)).then_some(Msg::UnitsPopup);
        }
        if over("system") {
            return (!matches!(open.shows, popup::Shows::System)).then_some(Msg::SystemPopup);
        }
        if over("weather") {
            return (!matches!(open.shows, popup::Shows::Weather)).then_some(Msg::WeatherPopup);
        }
        let controls: [(&str, Option<&'static str>, bool); 4] = [
            ("control", None, true),
            ("network", Some("wifi"), self.config.bar.network.on_click.is_empty()),
            ("sound", Some("sound"), self.config.bar.sound.on_click.is_empty()),
            ("battery", Some("power"), self.config.bar.battery.on_click.is_empty()),
        ];
        for (part, page, own) in controls {
            if own && over(part) {
                let same = matches!(&open.shows, popup::Shows::Control { page: shown, .. } if *shown == page);
                return (!same).then_some(Msg::Control(control::Msg::Open(page, part)));
            }
        }
        let item = self.tray.iter().find(|item| {
            self.part_on_screen(output, &format!("tray:{}", item.address))
                .is_some_and(|rect| rect.contains(x, y))
        })?;
        let showing = matches!(&open.shows, popup::Shows::Menu { address, .. } if *address == item.address);
        let asked = self
            .menu_asked
            .as_ref()
            .is_some_and(|(_, address)| *address == item.address);
        (!showing && !asked && item.menu.is_some()).then(|| Msg::TrayMenu(item.address.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_settings_target_resolves() {
        let dir = std::env::temp_dir().join(format!("yokoso-menu-targets-{}", std::process::id()));
        let all = crate::settings::all(dir);
        for &(part, _, target) in MODULE_SETTINGS {
            let ok = if target.contains('.') {
                all.iter().any(|setting| setting.key == target)
            } else {
                crate::settings::Page::named(target).is_some()
            };
            assert!(ok, "bar module {part:?} points to unknown settings target {target:?}");
        }
    }
}
