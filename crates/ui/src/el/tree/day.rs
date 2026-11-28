//! A stretch of the day in the tree: a press takes its nearer end there at
//! once, and the pointer moves it while held; the arrows move the lit end.

use super::{Id, Tree};
use crate::{
    el::{DayEl, Kind, day},
    geometry::Rect,
    input::Keysym,
};

impl<M: Clone> Tree<M> {
    /// The stretch `id`, and its bar's rect.
    fn day(&self, id: Id) -> Option<(&DayEl<M>, Rect)> {
        let (el, rect) = self.element(id)?;
        match &el.kind {
            Kind::Day(stretch) if stretch.on_change.is_some() => Some((stretch, day::bar(rect))),
            _ => None,
        }
    }

    /// Which end of the stretch `id` is lit: 0 its start, 1 its end.
    fn day_end(&self, id: Id) -> usize {
        self.states
            .get(&id)
            .and_then(|state| state.hover_row)
            .unwrap_or(0)
            .min(1)
    }

    /// The end `end` of `stretch` to `at`, if that makes a new stretch.
    fn day_set(stretch: &DayEl<M>, end: usize, at: u32) -> Option<M> {
        let (from, until) = if end == 0 {
            (at, stretch.until)
        } else {
            (stretch.from, at)
        };
        if from == until || (from, until) == (stretch.from, stretch.until) {
            return None;
        }
        stretch.on_change.as_ref().map(|change| change(from, until))
    }

    /// A press at `x` on the stretch `id`: its nearer end lit, and there.
    pub(super) fn day_press(&mut self, id: Id, x: f32) -> Option<M> {
        let (stretch, bar) = self.day(id)?;
        let end = day::nearer(stretch, bar, x);
        if let Some(state) = self.states.get_mut(&id) {
            state.hover_row = Some(end);
        }
        self.day_to(id, x)
    }

    /// The lit end of the stretch `id` to where `x` is, if that is new.
    pub(super) fn day_to(&self, id: Id, x: f32) -> Option<M> {
        let (stretch, bar) = self.day(id)?;
        Self::day_set(stretch, self.day_end(id), day::minutes_at(bar, x, stretch.step))
    }

    /// A key on the focused stretch `id`: left and right move the lit end
    /// a step, round the clock; pages an hour; up and down light the other
    /// end. None for a key it does not take.
    pub(super) fn day_key(&mut self, id: Id, keysym: Keysym) -> Option<Option<M>> {
        let (stretch, _) = self.day(id)?;
        let step = stretch.step.max(1) as i64;
        let by = match keysym {
            Keysym::Right => step,
            Keysym::Left => -step,
            Keysym::Page_Up => 60,
            Keysym::Page_Down => -60,
            Keysym::Up | Keysym::Down => {
                let other = 1 - self.day_end(id);
                if let Some(state) = self.states.get_mut(&id) {
                    state.hover_row = Some(other);
                }
                return Some(None);
            }
            _ => return None,
        };
        let end = self.day_end(id);
        let now = if end == 0 { stretch.from } else { stretch.until } as i64;
        let at = (now + by).rem_euclid(day::DAY as i64) as u32;
        Some(Self::day_set(stretch, end, at))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        el::{El, Size, day, tree::Tree},
        geometry::Rect,
        input::{Input, Key, KeyState, Keysym, Mods},
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Day(u32, u32),
    }

    /// `from` to `until` on a bar 480 across.
    fn tree(from: u32, until: u32) -> Tree<Msg> {
        let mut tree = Tree::default();
        tree.set(El::column(
            0.0,
            vec![El::day(from, until, Some(Msg::Day)).width(Size::Fixed(524.0))],
        ));
        tree.layout_with(
            Rect::new(0.0, 0.0, 600.0, 200.0),
            &mut |el: &El<Msg>, max| match el.kind {
                crate::el::Kind::Day(_) => day::measure(max),
                _ => (0.0, 0.0),
            },
        );
        tree
    }

    fn bar(tree: &Tree<Msg>) -> Rect {
        day::bar(tree.nodes()[1].rect)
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

    #[test]
    fn a_press_takes_the_nearer_end_there_and_the_pointer_moves_it() {
        let mut tree = tree(22 * 60, 7 * 60);
        let bar = bar(&tree);
        let y = bar.y + bar.h / 2.0;
        // Noon is nearer seven than ten at night: the end goes there.
        let x = day::x_of(bar, 12 * 60);
        tree.input(&Input::PointerMove { x, y });
        let pressed = tree.input(&Input::Press { button: 0x110, x, y }).messages;
        assert_eq!(pressed, vec![Msg::Day(22 * 60, 12 * 60)]);
        let x = day::x_of(bar, 8 * 60 + 15);
        assert_eq!(
            tree.input(&Input::PointerMove { x, y }).messages,
            vec![Msg::Day(22 * 60, 8 * 60 + 15)]
        );
        tree.input(&Input::Release { button: 0x110, x, y });
    }

    #[test]
    fn the_arrows_move_the_lit_end_round_the_clock_and_up_lights_the_other() {
        let mut tree = tree(23 * 60 + 45, 7 * 60);
        tree.input(&key(Keysym::Tab));
        // The start first: a quarter on, past midnight.
        assert_eq!(tree.input(&key(Keysym::Right)).messages, vec![Msg::Day(0, 7 * 60)]);
        assert_eq!(
            tree.input(&key(Keysym::Page_Down)).messages,
            vec![Msg::Day(22 * 60 + 45, 7 * 60)]
        );
        assert!(tree.input(&key(Keysym::Up)).messages.is_empty());
        assert_eq!(
            tree.input(&key(Keysym::Left)).messages,
            vec![Msg::Day(23 * 60 + 45, 6 * 60 + 45)]
        );
    }

    #[test]
    fn its_ends_never_meet() {
        let mut tree = tree(7 * 60, 7 * 60 + 15);
        tree.input(&key(Keysym::Tab));
        assert!(tree.input(&key(Keysym::Right)).messages.is_empty());
    }
}
