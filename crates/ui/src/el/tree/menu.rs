//! Menus in the tree, and time pickers: one opens at a time, over
//! everything; while it is open it takes the pointer and the keys, and
//! Escape closes it before it goes anywhere else.

use super::{Id, Tree};
use crate::{
    el::{Kind, MenuEl, TimeEl, menu, time},
    geometry::Rect,
    input::{Input, KeyState, Keysym},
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

    /// The time picker `id`, and its button's rect.
    pub(super) fn time(&self, id: Id) -> Option<(&TimeEl<M>, Rect)> {
        let (el, rect) = self.element(id)?;
        match &el.kind {
            Kind::Time(time) if time.on_pick.is_some() => Some((time, rect)),
            _ => None,
        }
    }

    /// Whether `id` opens something over everything: a menu or a time picker.
    pub(super) fn opens(&self, id: Id) -> bool {
        self.menu(id).is_some() || self.time(id).is_some()
    }

    /// Where the tree is drawn: what a menu's list stays inside.
    pub(super) fn bounds(&self) -> Rect {
        self.view.map_or(Rect::new(0.0, 0.0, 1e6, 1e6), |view| {
            Rect::new(0.0, 0.0, view.width, view.height)
        })
    }

    /// Opens the menu or time picker `id`, its chosen item highlighted.
    pub(super) fn open_menu(&mut self, id: Id) {
        let selected = if let Some((menu, _)) = self.menu(id) {
            menu.selected.unwrap_or(0)
        } else if let Some((time, _)) = self.time(id) {
            time::chosen(time)[0].unwrap_or(0)
        } else {
            return;
        };
        self.close_menu();
        if let Some(state) = self.states.get_mut(&id) {
            state.value.to(1.0);
            state.hover_row = Some(selected);
        }
        self.menu_open = Some(id);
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
            return Some(self.time_input(id, input));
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

    /// Input while the time picker `id` is open: an hour picked keeps it
    /// open, the highlight gone down to the minutes; a minute closes it.
    fn time_input(&mut self, id: Id, input: &Input) -> (Vec<M>, bool) {
        let Some((picker, rect)) = self.time(id) else {
            self.menu_open = None;
            return (Vec::new(), true);
        };
        let popup = time::popup(rect, self.bounds());
        let (hour, minute) = (picker.hour.unwrap_or(0), picker.minute.unwrap_or(0));
        let pick = |cell: usize| {
            let (is_hour, value) = time::value(cell);
            let (h, m) = if is_hour { (value, minute) } else { (hour, value) };
            picker.on_pick.as_ref().map(|pick| pick(h, m))
        };
        let minute_cell = time::chosen(picker)[1].unwrap_or(time::HOURS);
        let highlighted = self.states.get(&id).and_then(|state| state.hover_row);
        let mut highlight = highlighted;
        let mut messages = Vec::new();
        let mut close = false;
        let mut chose = |cell: usize, highlight: &mut Option<usize>, close: &mut bool| {
            messages.extend(pick(cell));
            if cell < time::HOURS {
                *highlight = Some(minute_cell);
            } else {
                *close = true;
            }
        };
        match input {
            Input::PointerMove { x, y } | Input::PointerEnter { x, y } => {
                if let Some(cell) = time::cell_at(popup, *x, *y) {
                    highlight = Some(cell);
                }
            }
            // A press on a cell picks it; anywhere else, it only closes.
            Input::Press { button: BTN_LEFT, x, y } => {
                match time::cell_at(popup, *x, *y) {
                    Some(cell) => chose(cell, &mut highlight, &mut close),
                    None => close = !popup.contains(*x, *y),
                }
                self.swallow_release = true;
            }
            Input::Key(key) if key.state != KeyState::Released => {
                let at = highlighted.unwrap_or(0);
                match key.keysym {
                    Keysym::Left => highlight = Some(time::step(at, -1, 0)),
                    Keysym::Right => highlight = Some(time::step(at, 1, 0)),
                    Keysym::Up => highlight = Some(time::step(at, 0, -1)),
                    Keysym::Down => highlight = Some(time::step(at, 0, 1)),
                    Keysym::Return | Keysym::KP_Enter | Keysym::space => chose(at, &mut highlight, &mut close),
                    Keysym::Escape | Keysym::Tab | Keysym::ISO_Left_Tab => close = true,
                    _ => {}
                }
            }
            Input::KeyboardLeave => close = true,
            _ => {}
        }
        if close {
            self.close_menu();
        } else if let Some(state) = self.states.get_mut(&id) {
            state.hover_row = highlight;
        }
        (messages, true)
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
        Time(u32, u32),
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

    fn picker(hour: u32, minute: u32) -> Tree<Msg> {
        let mut tree = Tree::default();
        tree.set(El::column(
            0.0,
            vec![
                El::time(Some(hour), Some(minute), Some(Msg::Time))
                    .width(Size::Fixed(40.0))
                    .height(Size::Fixed(40.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 600.0, 600.0), &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree
    }

    #[test]
    fn an_hour_picked_keeps_the_grid_open_and_a_minute_closes_it() {
        let mut tree = picker(22, 30);
        click(&mut tree, 20.0, 20.0);
        assert!(tree.menu_open.is_some());
        let popup = crate::el::time::popup(Rect::new(0.0, 0.0, 40.0, 40.0), Rect::new(0.0, 0.0, 600.0, 600.0));
        let at = |cell| {
            let rect = crate::el::time::cell_rect(popup, cell);
            (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        };
        let (x, y) = at(7);
        assert_eq!(click(&mut tree, x, y), vec![Msg::Time(7, 30)]);
        assert!(tree.menu_open.is_some());
        let (x, y) = at(crate::el::time::HOURS + 3);
        assert_eq!(click(&mut tree, x, y), vec![Msg::Time(22, 15)]);
        assert!(tree.menu_open.is_none());
    }

    #[test]
    fn the_keys_go_over_the_grid_from_the_hour_now() {
        let mut tree = picker(22, 30);
        tree.focus_visible = true;
        click(&mut tree, 20.0, 20.0);
        tree.input(&key(Keysym::Right));
        assert_eq!(tree.input(&key(Keysym::Return)).messages, vec![Msg::Time(23, 30)]);
        // Down to the minutes, at the one now: :30, then one to its right.
        tree.input(&key(Keysym::Right));
        assert_eq!(tree.input(&key(Keysym::Return)).messages, vec![Msg::Time(22, 35)]);
        assert!(tree.menu_open.is_none());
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
mod picker_by_field {
    use crate::{
        el::{El, Size, tree::Tree},
        geometry::Rect,
        input::{Input, Key, KeyState, Keysym, Mods},
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Time(u32, u32),
        Text(String),
        Left,
    }

    #[test]
    fn the_grid_keeps_its_highlight_as_the_tree_is_built_anew() {
        let view = || {
            El::column(
                0.0,
                vec![
                    El::row(
                        4.0,
                        vec![
                            El::field("23:00", "", Some(Msg::Text))
                                .on_leave(Msg::Left)
                                .width(Size::Fixed(110.0)),
                            El::time(Some(23), Some(0), Some(Msg::Time)).tooltip("Pick").key("pick"),
                        ],
                    )
                    .height(Size::Fixed(40.0)),
                ],
            )
        };
        let mut tree = Tree::default();
        tree.set(view());
        tree.layout_with(Rect::new(0.0, 500.0, 600.0, 600.0), &mut |_: &El<Msg>, _| (40.0, 40.0));
        let rect = tree.rect_of("pick").unwrap();
        let click = |tree: &mut Tree<Msg>, x: f32, y: f32| {
            tree.input(&Input::PointerMove { x, y });
            let mut all = tree.input(&Input::Press { button: 0x110, x, y }).messages;
            all.extend(tree.input(&Input::Release { button: 0x110, x, y }).messages);
            all
        };
        click(&mut tree, 20.0, 520.0);
        // Focus off the field sends something: the shell builds the tree anew.
        assert_eq!(click(&mut tree, rect.x + 20.0, rect.y + 20.0), vec![Msg::Left]);
        tree.set(view());
        tree.layout_with(Rect::new(0.0, 500.0, 600.0, 600.0), &mut |_: &El<Msg>, _| (40.0, 40.0));
        let key = |keysym| {
            Input::Key(Key {
                keysym,
                code: 0,
                text: None,
                state: KeyState::Pressed,
                mods: Mods::default(),
            })
        };
        tree.input(&key(Keysym::Up));
        assert_eq!(tree.input(&key(Keysym::Return)).messages, vec![Msg::Time(17, 0)]);
    }
}
