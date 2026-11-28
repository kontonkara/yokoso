//! Menus in the tree, and fields' lists of times: one opens at a time, over
//! everything. A menu takes the pointer and the keys while it is open; a
//! list of times takes what moves in it and picks, and the rest goes on to
//! its field, typed in still. Escape closes either before it goes anywhere
//! else.

use super::{Id, Tree};
use crate::{
    el::{Kind, MenuEl, TimeEl, menu, time},
    geometry::Rect,
    input::{Input, KeyState, Keysym, ScrollSource},
    theme::Theme,
};

/// The evdev code of the left button.
const BTN_LEFT: u32 = 0x110;

impl<M: Clone> Tree<M> {
    /// The menu `id`, and its button's rect.
    pub(super) fn menu(&self, id: Id) -> Option<(&MenuEl<M>, Rect)> {
        let (el, rect) = self.element(id)?;
        match &el.kind {
            Kind::Menu(menu) if menu.on_pick.is_some() => Some((menu, rect)),
            _ => None,
        }
    }

    /// The list of times of the field `id`, and the field's rect.
    pub(super) fn time(&self, id: Id) -> Option<(&TimeEl<M>, Rect)> {
        let (el, rect) = self.element(id)?;
        match &el.kind {
            Kind::Field(field) if field.on_change.is_some() => field
                .time
                .as_ref()
                .filter(|time| time.on_pick.is_some())
                .map(|time| (time, rect)),
            _ => None,
        }
    }

    /// Whether `id` opens something over everything: a menu or a field's
    /// list of times.
    pub(super) fn opens(&self, id: Id) -> bool {
        self.menu(id).is_some() || self.time(id).is_some()
    }

    /// Where the tree is drawn: what a menu's list stays inside.
    pub(super) fn bounds(&self) -> Rect {
        self.view.map_or(Rect::new(0.0, 0.0, 1e6, 1e6), |view| {
            Rect::new(0.0, 0.0, view.width, view.height)
        })
    }

    /// Opens the menu or list of times `id`, its chosen item lit; the
    /// hours scrolled for the chosen one to be in the middle.
    pub(super) fn open_menu(&mut self, id: Id) {
        let (selected, scroll, seen) = if let Some((menu, _)) = self.menu(id) {
            (menu.selected.unwrap_or(0), None, None)
        } else if let Some((time, _)) = self.time(id) {
            let hour = time::chosen(time)[0];
            let lit = hour.unwrap_or(0);
            (lit, Some(time::scroll_to(lit)), hour)
        } else {
            return;
        };
        if self.menu_open == Some(id) {
            return;
        }
        self.close_menu();
        if let Some(state) = self.states.get_mut(&id) {
            state.value.to(1.0);
            state.hover_row = Some(selected);
            state.seen_hour = seen;
            if let Some(scroll) = scroll {
                state.scroll.snap(scroll);
            }
        }
        self.menu_open = Some(id);
    }

    /// The open list of times follows an hour typed in its field: lit, and
    /// scrolled into sight. One picked from the list is seen already.
    pub(super) fn follow_typed_time(&mut self) {
        let Some(id) = self.menu_open else { return };
        let Some(hour) = self.time(id).and_then(|(time, _)| time::chosen(time)[0]) else {
            return;
        };
        if let Some(state) = self.states.get_mut(&id)
            && state.seen_hour != Some(hour)
        {
            state.seen_hour = Some(hour);
            state.hover_row = Some(hour);
            state.scroll.snap(time::scroll_to(hour));
        }
    }

    /// What is open over everything, if anything: the item or cell lit in it.
    pub fn open_highlight(&self) -> Option<Option<usize>> {
        let id = self.menu_open?;
        Some(self.states.get(&id).and_then(|state| state.hover_row))
    }

    pub(super) fn close_menu(&mut self) {
        if let Some(id) = self.menu_open.take()
            && let Some(state) = self.states.get_mut(&id)
        {
            state.value.to(0.0);
        }
    }

    /// Input while a menu is open: it takes all of it. The messages, and
    /// whether anything shows a change; None when no menu is open.
    pub(super) fn menu_input(&mut self, input: &Input, theme: &Theme) -> Option<(Vec<M>, bool)> {
        let id = self.menu_open?;
        if self.time(id).is_some() {
            return self.time_input(id, input);
        }
        let Some((menu, rect)) = self.menu(id) else {
            self.menu_open = None;
            return None;
        };
        let popup = menu::popup(menu, rect, self.bounds(), theme);
        let count = menu.items.len();
        let pick = |at: usize| menu.on_pick.as_ref().map(|pick| pick(at));
        let mut messages = Vec::new();
        let highlighted = self.states.get(&id).and_then(|state| state.hover_row);
        let mut highlight = highlighted;
        let mut close = false;
        match input {
            Input::PointerMove { x, y } | Input::PointerEnter { x, y } => {
                if let Some(at) = menu::item_at(menu, popup, *x, *y, theme) {
                    highlight = Some(at);
                }
            }
            // A press on an item picks it; anywhere else, it only closes.
            Input::Press { button: BTN_LEFT, x, y } => {
                if let Some(at) = menu::item_at(menu, popup, *x, *y, theme) {
                    messages.extend(pick(at));
                }
                close = true;
                self.swallow_release = true;
            }
            Input::Key(key) if key.state != KeyState::Released => match key.keysym {
                Keysym::Down => highlight = Some(highlighted.map_or(0, |at| (at + 1).min(count.saturating_sub(1)))),
                Keysym::Up => highlight = Some(highlighted.map_or(0, |at| at.saturating_sub(1))),
                Keysym::Home => highlight = Some(0),
                Keysym::End => highlight = Some(count.saturating_sub(1)),
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    messages.extend(highlighted.and_then(pick));
                    close = true;
                }
                Keysym::Escape | Keysym::Tab | Keysym::ISO_Left_Tab => close = true,
                _ => {}
            },
            Input::KeyboardLeave => close = true,
            _ => {}
        }
        if close {
            self.close_menu();
        } else if let Some(state) = self.states.get_mut(&id) {
            state.hover_row = highlight;
        }
        Some((messages, true))
    }

    /// Input while the list of times of the field `id` is open: what moves
    /// in it, picks from it, or closes it; None for what goes on to the
    /// field, typed in still. An hour picked keeps it open, the light gone
    /// across to the minutes; a minute picked closes it.
    fn time_input(&mut self, id: Id, input: &Input) -> Option<(Vec<M>, bool)> {
        let Some((list, field)) = self.time(id) else {
            self.menu_open = None;
            return None;
        };
        let popup = time::popup(field, self.bounds());
        let (hour, minute) = (list.hour.unwrap_or(0), list.minute.unwrap_or(0));
        let pick = |cell: usize| {
            let (is_hour, value) = time::value(cell);
            let (h, m) = if is_hour { (value, minute) } else { (hour, value) };
            list.on_pick.as_ref().map(|pick| pick(h, m))
        };
        let minute_cell = time::chosen(list)[1].unwrap_or(time::HOURS);
        let state = self.states.get(&id);
        let highlighted = state.and_then(|state| state.hover_row);
        let mut scroll = state.map_or(0.0, |state| state.scroll.value);
        let mut highlight = highlighted;
        let mut messages = Vec::new();
        let mut close = false;
        // An hour picked is seen: the light stays on the minutes as the
        // field comes back with it.
        let mut seen = None;
        let mut chose = |cell: usize, highlight: &mut Option<usize>, close: &mut bool| {
            messages.extend(pick(cell));
            if cell < time::HOURS {
                seen = Some(cell);
                *highlight = Some(minute_cell);
            } else {
                *close = true;
            }
        };
        let mut passed = false;
        match input {
            Input::PointerMove { x, y } | Input::PointerEnter { x, y } => {
                if let Some(cell) = time::cell_at(popup, scroll, *x, *y) {
                    highlight = Some(cell);
                }
                passed = !popup.contains(*x, *y);
            }
            // A press on a cell picks it; on the field, it goes there; off
            // both, it only closes.
            Input::Press { button: BTN_LEFT, x, y } => match time::cell_at(popup, scroll, *x, *y) {
                Some(cell) => {
                    chose(cell, &mut highlight, &mut close);
                    self.swallow_release = true;
                }
                None if popup.contains(*x, *y) => self.swallow_release = true,
                None if field.contains(*x, *y) => passed = true,
                None => {
                    close = true;
                    self.swallow_release = true;
                }
            },
            // The wheel on the hours scrolls them; anywhere else on it, nothing.
            Input::Scroll(wheel) => match self.pointer {
                Some((x, y)) if time::on_hours(popup, x, y) => {
                    let by = match wheel.source {
                        ScrollSource::Wheel | ScrollSource::WheelTilt => wheel.steps_y * 32.0,
                        _ => wheel.y,
                    };
                    scroll = (scroll + by).clamp(0.0, time::max_scroll());
                }
                Some((x, y)) => passed = !popup.contains(x, y),
                None => passed = true,
            },
            Input::Key(key) if key.state != KeyState::Released => {
                let at = highlighted.unwrap_or(0);
                let to = match key.keysym {
                    Keysym::Left => Some(time::step(at, -1, 0, scroll)),
                    Keysym::Right => Some(time::step(at, 1, 0, scroll)),
                    Keysym::Up => Some(time::step(at, 0, -1, scroll)),
                    Keysym::Down => Some(time::step(at, 0, 1, scroll)),
                    _ => None,
                };
                match key.keysym {
                    _ if to.is_some() => {
                        highlight = to;
                        scroll = time::scroll_showing(to.unwrap_or(0), scroll);
                    }
                    Keysym::Return | Keysym::KP_Enter => chose(at, &mut highlight, &mut close),
                    Keysym::Escape => close = true,
                    // Off the field: closed, and the focus goes on.
                    Keysym::Tab | Keysym::ISO_Left_Tab => {
                        close = true;
                        passed = true;
                    }
                    _ => passed = true,
                }
            }
            Input::KeyboardLeave => {
                close = true;
                passed = true;
            }
            _ => passed = true,
        }
        if close {
            self.close_menu();
        } else if let Some(state) = self.states.get_mut(&id) {
            state.hover_row = highlight;
            state.scroll.snap(scroll);
            if seen.is_some() {
                state.seen_hour = seen;
            }
        }
        if passed && messages.is_empty() {
            return None;
        }
        Some((messages, true))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        el::{ButtonStyle, El, Size, tree::Tree},
        geometry::Rect,
        input::{Input, Key, KeyState, Keysym, Mods},
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pick(usize),
        Button,
        Left,
    }

    fn tree() -> Tree<Msg> {
        let mut tree = Tree::default();
        tree.set(El::column(
            0.0,
            vec![
                El::menu(
                    vec!["one".into(), "two".into(), "three".into()],
                    Some(0),
                    "",
                    Some(Msg::Pick),
                )
                .width(Size::Fixed(200.0))
                .height(Size::Fixed(40.0)),
                El::button("under", ButtonStyle::Tonal, Some(Msg::Button))
                    .width(Size::Fixed(200.0))
                    .height(Size::Fixed(40.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 400.0, 400.0), &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree
    }

    fn key(keysym: Keysym) -> Input {
        Input::Key(Key {
            keysym,
            code: 0,
            text: None,
            state: KeyState::Pressed,
            mods: Mods::default(),
        })
    }

    fn click(tree: &mut Tree<Msg>, x: f32, y: f32) -> Vec<Msg> {
        tree.input(&Input::PointerMove { x, y });
        let mut all = tree.input(&Input::Press { button: 0x110, x, y }).messages;
        all.extend(tree.input(&Input::Release { button: 0x110, x, y }).messages);
        all
    }

    #[test]
    fn a_click_opens_it_and_the_keys_pick() {
        let mut tree = tree();
        click(&mut tree, 20.0, 20.0);
        assert!(tree.menu_open.is_some());
        tree.input(&key(Keysym::Down));
        tree.input(&key(Keysym::Down));
        assert_eq!(tree.input(&key(Keysym::Return)).messages, vec![Msg::Pick(2)]);
        assert!(tree.menu_open.is_none());
    }

    #[test]
    fn escape_closes_it_before_going_anywhere_else() {
        let mut tree = tree();
        click(&mut tree, 20.0, 20.0);
        let first = tree.input(&key(Keysym::Escape));
        assert!(!first.escaped && tree.menu_open.is_none());
        assert!(tree.input(&key(Keysym::Escape)).escaped);
    }

    #[test]
    fn a_click_away_only_closes_it() {
        let mut tree = tree();
        click(&mut tree, 20.0, 20.0);
        // The button under it is where the list is not: x past the list.
        assert_eq!(click(&mut tree, 350.0, 60.0), Vec::<Msg>::new());
        assert!(tree.menu_open.is_none());
        // Now the button takes clicks again.
        assert_eq!(click(&mut tree, 20.0, 60.0), vec![Msg::Button]);
    }

    #[test]
    fn a_click_on_an_item_picks_it() {
        let mut tree = tree();
        click(&mut tree, 20.0, 20.0);
        // The list opens under the button: its second item, about 4 + 40 + 20 down.
        assert_eq!(
            click(&mut tree, 20.0, 40.0 + 4.0 + 4.0 + 40.0 + 20.0),
            vec![Msg::Pick(1)]
        );
    }

    #[test]
    fn a_field_tells_when_focus_moves_off_it() {
        let mut tree = Tree::default();
        tree.set(El::column(
            0.0,
            vec![
                El::field("", "", Some(|_| Msg::Button))
                    .on_leave(Msg::Left)
                    .width(Size::Fixed(200.0))
                    .height(Size::Fixed(40.0)),
                El::button("under", ButtonStyle::Tonal, Some(Msg::Button))
                    .width(Size::Fixed(200.0))
                    .height(Size::Fixed(40.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 400.0, 400.0), &mut |_: &El<Msg>, _| (0.0, 0.0));
        assert!(click(&mut tree, 20.0, 20.0).is_empty());
        assert_eq!(click(&mut tree, 20.0, 60.0), vec![Msg::Left, Msg::Button]);
    }
}

#[cfg(test)]
mod times_by_field {
    use crate::{
        el::{El, Size, time, tree::Tree},
        geometry::Rect,
        input::{Input, Key, KeyState, Keysym, Mods, Scroll, ScrollSource},
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Time(u32, u32),
        Text(String),
        Left,
    }

    const SPACE: Rect = Rect::new(0.0, 0.0, 600.0, 600.0);
    const FIELD: Rect = Rect::new(0.0, 0.0, 110.0, 40.0);

    fn view(hour: u32, minute: u32) -> El<Msg> {
        El::column(
            0.0,
            vec![
                El::field(format!("{hour:02}:{minute:02}"), "", Some(Msg::Text))
                    .time_list(Some(hour), Some(minute), Msg::Time)
                    .on_leave(Msg::Left)
                    .width(Size::Fixed(FIELD.w))
                    .height(Size::Fixed(FIELD.h))
                    .key("time"),
                El::field("", "", Some(Msg::Text))
                    .width(Size::Fixed(FIELD.w))
                    .height(Size::Fixed(FIELD.h)),
            ],
        )
    }

    fn tree(hour: u32, minute: u32) -> Tree<Msg> {
        let mut tree = Tree::default();
        tree.set(view(hour, minute));
        tree.layout_with(SPACE, &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree
    }

    fn click(tree: &mut Tree<Msg>, x: f32, y: f32) -> Vec<Msg> {
        tree.input(&Input::PointerMove { x, y });
        let mut all = tree.input(&Input::Press { button: 0x110, x, y }).messages;
        all.extend(tree.input(&Input::Release { button: 0x110, x, y }).messages);
        all
    }

    fn key(keysym: Keysym, text: Option<&str>) -> Input {
        Input::Key(Key {
            keysym,
            code: 0,
            text: text.map(str::to_owned),
            state: KeyState::Pressed,
            mods: Mods::default(),
        })
    }

    /// The middle of `cell` in the open list, the hours scrolled `scroll`.
    fn at(cell: usize, scroll: f32) -> (f32, f32) {
        let rect = time::cell_rect(time::popup(FIELD, SPACE), cell, scroll);
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    #[test]
    fn a_click_on_the_field_opens_its_list_an_hour_keeps_it_and_a_minute_closes_it() {
        let mut tree = tree(22, 30);
        click(&mut tree, 20.0, 20.0);
        assert!(tree.menu_open.is_some(), "open");
        // The hours scrolled for 22 to show; 20 is there to pick.
        let (x, y) = at(20, time::scroll_to(22));
        assert_eq!(click(&mut tree, x, y), vec![Msg::Time(20, 30)]);
        assert!(tree.menu_open.is_some(), "an hour keeps it open");
        let (x, y) = at(time::HOURS + 1, 0.0);
        assert_eq!(click(&mut tree, x, y), vec![Msg::Time(22, 15)]);
        assert!(tree.menu_open.is_none(), "a minute closes it");
    }

    #[test]
    fn typing_goes_on_to_the_field_while_the_keys_move_in_the_list() {
        let mut tree = tree(22, 30);
        click(&mut tree, 20.0, 20.0);
        let typed = tree.input(&key(Keysym::_1, Some("1"))).messages;
        assert!(matches!(typed.as_slice(), [Msg::Text(_)]), "typed: {typed:?}");
        assert!(tree.menu_open.is_some());
        tree.input(&key(Keysym::Down, None));
        assert_eq!(tree.input(&key(Keysym::Return, None)).messages, vec![Msg::Time(23, 30)]);
        // Across at the minute it holds, :30, then one down.
        tree.input(&key(Keysym::Down, None));
        assert_eq!(tree.input(&key(Keysym::Return, None)).messages, vec![Msg::Time(22, 45)]);
        assert!(tree.menu_open.is_none());
    }

    #[test]
    fn the_wheel_scrolls_the_hours_and_tab_closes_it_and_goes_on() {
        let mut tree = tree(22, 30);
        click(&mut tree, 20.0, 20.0);
        let (x, y) = at(22, time::scroll_to(22));
        tree.input(&Input::PointerMove { x, y });
        tree.input(&Input::Scroll(Scroll {
            steps_y: -30.0,
            source: ScrollSource::Wheel,
            ..Default::default()
        }));
        // At the top now: midnight is there to pick.
        let (x, y) = at(0, 0.0);
        assert_eq!(click(&mut tree, x, y), vec![Msg::Time(0, 30)]);
        // Tab: the list closes and the focus goes on, the field told.
        let out = tree.input(&key(Keysym::Tab, None));
        assert!(tree.menu_open.is_none());
        assert_eq!(out.messages, vec![Msg::Left]);
    }

    #[test]
    fn the_list_keeps_its_light_as_the_tree_is_built_anew() {
        let mut tree = tree(23, 0);
        click(&mut tree, 20.0, 20.0);
        // Typed in, the shell builds the tree anew.
        tree.input(&key(Keysym::_1, Some("1")));
        tree.set(view(23, 0));
        tree.layout_with(SPACE, &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree.input(&key(Keysym::Up, None));
        assert_eq!(tree.input(&key(Keysym::Return, None)).messages, vec![Msg::Time(22, 0)]);
        // Another hour typed: the light goes to it.
        tree.set(view(7, 0));
        tree.layout_with(SPACE, &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree.input(&key(Keysym::Up, None));
        assert_eq!(tree.input(&key(Keysym::Return, None)).messages, vec![Msg::Time(6, 0)]);
        // That hour picked comes back in the field: the light stays on the
        // minutes, at the one it holds.
        tree.set(view(6, 0));
        tree.layout_with(SPACE, &mut |_: &El<Msg>, _| (0.0, 0.0));
        assert_eq!(tree.input(&key(Keysym::Return, None)).messages, vec![Msg::Time(6, 0)]);
        assert!(tree.menu_open.is_none());
    }
}
