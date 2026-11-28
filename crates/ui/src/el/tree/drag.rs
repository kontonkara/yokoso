//! Dragging in the tree: a pressed group that can be dragged, taken past a
//! few pixels, follows the pointer; the drop zone of its group under the
//! pointer shows where it would go, and the release there tells the zone.

use super::{Id, Tree, walk};
use crate::{
    app::Frame,
    el::{Drag, El, Kind},
    geometry::Rect,
    theme::Theme,
};

/// How far the pointer goes, pressed, before a press becomes a drag.
const SLOP: f32 = 6.0;

/// A drag under way: what is taken, where the pointer holds it, where the
/// pointer is, and where it would go now: a zone and the place in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragging {
    pub id: Id,
    pub drag: Drag,
    pub grab: (f32, f32),
    pub at: (f32, f32),
    pub target: Option<(Id, usize)>,
}

/// The node at each index's zone of `group`: the nearest ancestor that
/// takes it, if any.
fn zone_of<M>(all: &[(&El<M>, Id, Option<usize>)], at: usize, group: &str) -> Option<usize> {
    let mut up = all[at].2;
    while let Some(parent) = up {
        if all[parent].0.drop.as_ref().is_some_and(|drop| drop.group == group) {
            return Some(parent);
        }
        up = all[parent].2;
    }
    None
}

fn drag_of<M>(el: &El<M>) -> Option<Drag> {
    match &el.kind {
        Kind::Press(press) => press.drag,
        _ => None,
    }
}

/// Whether a zone lays its items out across, as a row, or down.
fn across<M>(el: &El<M>) -> bool {
    matches!(el.kind, Kind::Row { .. })
}

impl<M: Clone> Tree<M> {
    /// The pointer moved, pressed on `id`: past the slop on what can be
    /// dragged, a drag starts; while one goes on, it follows. Whether it
    /// shows a change.
    pub(super) fn drag_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(dragging) = &mut self.dragging {
            dragging.at = (x, y);
            self.dragging_target();
            return true;
        }
        let Some(id) = self.pressed else { return false };
        let Some(el) = self.el.as_ref() else { return false };
        let mut all = Vec::new();
        walk(el, super::ROOT, None, &mut all);
        let Some(at) = all.iter().position(|(_, found, _)| *found == id) else {
            return false;
        };
        let Some(drag) = drag_of(all[at].0) else { return false };
        let (from_x, from_y) = (self.press_x, self.press_y);
        if (x - from_x).hypot(y - from_y) < SLOP {
            return false;
        }
        let Some(rect) = self.nodes.get(at).map(|node| node.rect) else {
            return false;
        };
        self.dragging = Some(Dragging {
            id,
            drag,
            grab: (from_x - rect.x, from_y - rect.y),
            at: (x, y),
            target: None,
        });
        self.dragging_target();
        true
    }

    /// Where the drag would go now: the zone of its group under the
    /// pointer, and how many of its items, the dragged one left out, come
    /// before the pointer.
    fn dragging_target(&mut self) {
        let Some(dragging) = &self.dragging else { return };
        let Some(el) = self.el.as_ref() else { return };
        let (x, y) = dragging.at;
        let group = dragging.drag.group;
        let mut all = Vec::new();
        walk(el, super::ROOT, None, &mut all);
        let zone = (0..all.len()).rev().find(|at| {
            all[*at].0.drop.as_ref().is_some_and(|drop| drop.group == group)
                && self.nodes.get(*at).is_some_and(|node| node.rect.contains(x, y))
        });
        let target = zone.map(|zone| {
            let across = across(all[zone].0);
            let items: Vec<usize> = (0..all.len())
                .filter(|at| drag_of(all[*at].0).is_some_and(|drag| drag.group == group))
                .filter(|at| zone_of(&all, *at, group) == Some(zone))
                .collect();
            let start = |rect: Rect| if across { rect.x } else { rect.y };
            // Where the shell lays the dragged thing out over the zone, what
            // comes after it is as far on as it takes: counted as if it were
            // not there, or the room it makes would move where it goes.
            let dragged = items
                .iter()
                .find(|at| all[**at].1 == dragging.id)
                .map(|at| self.nodes[*at].rect);
            let room = match dragged {
                Some(dragged) if all[zone].0.drop.as_ref().is_some_and(|drop| drop.on_over.is_some()) => items
                    .iter()
                    .map(|at| start(self.nodes[*at].rect))
                    .filter(|at| *at > start(dragged))
                    .min_by(f32::total_cmp)
                    .map_or(0.0, |next| next - start(dragged)),
                _ => 0.0,
            };
            let before = items
                .iter()
                .filter(|at| all[**at].1 != dragging.id)
                .filter(|at| {
                    let rect = self.nodes[**at].rect;
                    let after = dragged.is_some_and(|dragged| start(rect) > start(dragged));
                    let shift = if after { room } else { 0.0 };
                    if across {
                        rect.x - shift + rect.w / 2.0 < x
                    } else {
                        rect.y - shift + rect.h / 2.0 < y
                    }
                })
                .count();
            (all[zone].1, before)
        });
        let item = dragging.drag.item;
        let was = dragging.target;
        if let Some(dragging) = &mut self.dragging {
            dragging.target = target;
        }
        if target != was {
            // Off the zone it was over, and over the one it is over now.
            if let Some((zone, _)) = was.filter(|(zone, _)| target.is_none_or(|(now, _)| now != *zone)) {
                self.tell_over(zone, item, None);
            }
            if let Some((zone, place)) = target {
                self.tell_over(zone, item, Some(place));
            }
        }
    }

    /// The zone `zone` told a drag of `item` is over it at `place`, or off it.
    fn tell_over(&mut self, zone: Id, item: u64, place: Option<usize>) {
        let over = self
            .element(zone)
            .and_then(|(el, _)| el.drop.as_ref())
            .and_then(|drop| drop.on_over.clone());
        if let Some(over) = over {
            self.left.push(over(item, place));
        }
    }

    /// The drag let go of, as Escape does: put back, the zone it was over
    /// told it went; or what can be dragged, held still. Whether there was
    /// one.
    pub(super) fn drag_cancel(&mut self) -> bool {
        let Some(dragging) = self.dragging.take() else {
            // Held, not moved yet: in the hand all the same, let go and
            // nothing more, its release swallowed.
            let held = self
                .pressed
                .filter(|id| self.press_el(*id).is_some_and(|press| press.drag.is_some()));
            if held.is_some() {
                self.pressed = None;
                self.set_spring(held, |s| s.press.to(0.0));
                self.swallow_release = true;
            }
            return held.is_some();
        };
        if let Some((zone, _)) = dragging.target {
            self.tell_over(zone, dragging.drag.item, None);
        }
        true
    }

    /// The press let go while dragging: the zone it is over told, if any.
    pub(super) fn drag_release(&mut self) -> Option<M> {
        let dragging = self.dragging.take()?;
        let (zone, place) = dragging.target?;
        let (el, _) = self.element(zone)?;
        let drop = el.drop.as_ref()?;
        Some((drop.on_drop)(dragging.drag.item, place))
    }

    /// Whether `id` is what is being dragged.
    pub fn dragged(&self) -> Option<Id> {
        self.dragging.as_ref().map(|dragging| dragging.id)
    }

    /// Where the dragged thing would go: a line between the items of the
    /// zone it is over, across or down as they are laid out.
    pub(super) fn drop_line(&self) -> Option<Rect> {
        let dragging = self.dragging.as_ref()?;
        let (zone, place) = dragging.target?;
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, super::ROOT, None, &mut all);
        let zone_at = all.iter().position(|(_, id, _)| *id == zone)?;
        // Where the shell lays it out meanwhile, the room it makes shows where.
        if all[zone_at].0.drop.as_ref().is_some_and(|drop| drop.on_over.is_some()) {
            return None;
        }
        let group = dragging.drag.group;
        let items: Vec<Rect> = (0..all.len())
            .filter(|at| all[*at].1 != dragging.id)
            .filter(|at| drag_of(all[*at].0).is_some_and(|drag| drag.group == group))
            .filter(|at| zone_of(&all, *at, group) == Some(zone_at))
            .map(|at| self.nodes[at].rect)
            .collect();
        let area = self.nodes.get(zone_at)?.rect;
        let thick = 3.0;
        Some(if across(all[zone_at].0) {
            let x = match (place.checked_sub(1).and_then(|at| items.get(at)), items.get(place)) {
                (Some(before), Some(after)) => (before.right() + after.x) / 2.0,
                (Some(before), None) => before.right() + 2.0,
                (None, Some(after)) => after.x - 2.0,
                (None, None) => area.x + area.w / 2.0,
            };
            let (top, height) = items
                .first()
                .map_or((area.y + 4.0, area.h - 8.0), |item| (item.y, item.h));
            Rect::new(x - thick / 2.0, top, thick, height)
        } else {
            let y = match (place.checked_sub(1).and_then(|at| items.get(at)), items.get(place)) {
                (Some(before), Some(after)) => (before.bottom() + after.y) / 2.0,
                (Some(before), None) => before.bottom() + 2.0,
                (None, Some(after)) => after.y - 2.0,
                (None, None) => area.y + area.h / 2.0,
            };
            let (left, width) = items
                .first()
                .map_or((area.x + 8.0, area.w - 16.0), |item| (item.x, item.w));
            Rect::new(left, y - thick / 2.0, width, thick)
        })
    }

    /// The line where it would go, and the dragged thing lifted at the
    /// pointer, over everything else.
    pub(super) fn paint_drag(&self, all: &[(&El<M>, Id, Option<usize>)], frame: &mut Frame, theme: &Theme) {
        let Some(dragging) = &self.dragging else { return };
        let colors = &theme.colors;
        if let Some(line) = self.drop_line() {
            frame.fill(line, line.w.min(line.h) / 2.0, colors.primary);
        }
        let Some(start) = all.iter().position(|(_, id, _)| *id == dragging.id) else {
            return;
        };
        let rect = self.nodes[start].rect;
        let (dx, dy) = (
            dragging.at.0 - dragging.grab.0 - rect.x,
            dragging.at.1 - dragging.grab.1 - rect.y,
        );
        let base = frame.offset();
        frame.set_offset(base.0 + dx, base.1 + dy);
        let radius = (rect.h / 2.0).min(theme.sizes.radius);
        frame.shadow(rect, radius, 12.0, colors.shadow.alpha(0.35));
        frame.fill(rect, radius, colors.surface_container_highest);
        // It and all it holds: the nodes after it whose ancestors reach it.
        let mut inside = vec![false; all.len()];
        for at in start..all.len() {
            inside[at] = at == start || all[at].2.is_some_and(|parent| inside[parent]);
            if !inside[at] {
                if at > start {
                    break;
                }
                continue;
            }
            let (el, id, _) = all[at];
            let Some(state) = self.states.get(&id) else { continue };
            let laid = self.paragraphs.get(&id).map_or(&[][..], Vec::as_slice);
            super::super::kinds::paint(el, self.nodes[at].rect, state, laid, false, frame, theme);
        }
        frame.set_offset(base.0, base.1);
    }
}

impl<M: Clone> Tree<M> {
    /// An arrow on a pressed group that takes them: what it sends.
    pub(super) fn arrows_key(&self, id: Id, keysym: crate::input::Keysym) -> Option<M> {
        use crate::input::Keysym;
        let (dx, dy) = match keysym {
            Keysym::Left => (-1, 0),
            Keysym::Right => (1, 0),
            Keysym::Up => (0, -1),
            Keysym::Down => (0, 1),
            _ => return None,
        };
        let on_arrows = self.press_el(id)?.on_arrows.clone()?;
        Some(on_arrows(dx, dy))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        el::{El, Size, tree::Tree},
        geometry::Rect,
        input::{Input, Key, KeyState, Keysym, Mods},
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Drop(u64, usize),
        Press(u64),
        Arrows(u64, i32, i32),
    }

    /// Three in a column, each 40 tall, that can be dragged in it.
    fn tree() -> Tree<Msg> {
        let mut tree = Tree::default();
        let item = |n: u64| {
            El::press(0.0, vec![], Some(Msg::Press(n)))
                .draggable("parts", n)
                .on_arrows(move |dx, dy| Msg::Arrows(n, dx, dy))
                .key(("item", n))
                .width(Size::Fixed(200.0))
                .height(Size::Fixed(40.0))
        };
        tree.set(El::column(
            0.0,
            vec![El::column(0.0, (0..3).map(item).collect()).drop_zone("parts", Msg::Drop)],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 400.0, 400.0), &mut |_: &El<Msg>, _| (0.0, 0.0));
        tree
    }

    #[test]
    fn escape_on_a_part_held_still_lets_it_go_and_goes_no_further() {
        let mut tree = tree();
        tree.input(&Input::PointerMove { x: 20.0, y: 20.0 });
        tree.input(&Input::Press {
            button: 0x110,
            x: 20.0,
            y: 20.0,
        });
        let escape = Input::Key(Key {
            keysym: Keysym::Escape,
            code: 1,
            text: None,
            state: KeyState::Pressed,
            mods: Mods::default(),
        });
        assert!(!tree.input(&escape).escaped, "Escape went on, as to close the window");
        let release = tree.input(&Input::Release {
            button: 0x110,
            x: 20.0,
            y: 20.0,
        });
        assert!(
            release.messages.is_empty(),
            "let go, it was still clicked: {:?}",
            release.messages
        );
        // Held nothing now: Escape goes on.
        assert!(tree.input(&escape).escaped);
    }

    #[test]
    fn a_press_taken_past_the_slop_drops_where_the_pointer_lets_it_go() {
        let mut tree = tree();
        tree.input(&Input::PointerMove { x: 20.0, y: 20.0 });
        tree.input(&Input::Press {
            button: 0x110,
            x: 20.0,
            y: 20.0,
        });
        tree.input(&Input::PointerMove { x: 22.0, y: 60.0 });
        assert!(tree.dragged().is_some());
        tree.input(&Input::PointerMove { x: 22.0, y: 110.0 });
        assert!(tree.drop_line().is_some());
        // Below the last's middle: after both others.
        let done = tree.input(&Input::Release {
            button: 0x110,
            x: 22.0,
            y: 110.0,
        });
        assert_eq!(done.messages, vec![Msg::Drop(0, 2)]);
        assert!(tree.dragged().is_none());
    }

    #[test]
    fn escape_puts_back_what_is_dragged_and_goes_no_further() {
        let mut tree = tree();
        tree.input(&Input::PointerMove { x: 20.0, y: 20.0 });
        tree.input(&Input::Press {
            button: 0x110,
            x: 20.0,
            y: 20.0,
        });
        tree.input(&Input::PointerMove { x: 22.0, y: 110.0 });
        let escape = Input::Key(Key {
            keysym: Keysym::Escape,
            code: 0,
            text: None,
            state: KeyState::Pressed,
            mods: Mods::default(),
        });
        assert!(!tree.input(&escape).escaped);
        assert!(tree.dragged().is_none());
        let done = tree.input(&Input::Release {
            button: 0x110,
            x: 22.0,
            y: 110.0,
        });
        assert!(done.messages.is_empty());
    }

    #[test]
    fn a_press_that_stays_put_is_a_click() {
        let mut tree = tree();
        tree.input(&Input::PointerMove { x: 20.0, y: 60.0 });
        tree.input(&Input::Press {
            button: 0x110,
            x: 20.0,
            y: 60.0,
        });
        tree.input(&Input::PointerMove { x: 22.0, y: 62.0 });
        let done = tree.input(&Input::Release {
            button: 0x110,
            x: 22.0,
            y: 62.0,
        });
        assert_eq!(done.messages, vec![Msg::Press(1)]);
    }

    #[test]
    fn the_arrows_go_to_it_in_place_of_focus() {
        let mut tree = tree();
        tree.input(&Input::PointerMove { x: 20.0, y: 60.0 });
        tree.input(&Input::Press {
            button: 0x110,
            x: 20.0,
            y: 60.0,
        });
        tree.input(&Input::Release {
            button: 0x110,
            x: 20.0,
            y: 60.0,
        });
        let key = Input::Key(Key {
            keysym: Keysym::Down,
            code: 0,
            text: None,
            state: KeyState::Pressed,
            mods: Mods::default(),
        });
        assert_eq!(tree.input(&key).messages, vec![Msg::Arrows(1, 0, 1)]);
    }
}
