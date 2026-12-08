//! The tree the toolkit keeps beside the shell's descriptions: every
//! element's id, rect and role after layout, and what it keeps between
//! rebuilds — its springs and the like — by its id.

mod day;
mod drag;
mod field;
mod leaving;
mod list;
mod menu;

use std::collections::{HashMap, HashSet};

use super::{El, Kind, SliderEl, kinds, layout};
use crate::{
    app::{Frame, View},
    geometry::Rect,
    input::{Input, KeyState, Keysym},
    motion::{Part, Spring},
    text::{Paragraph, Text},
    theme::Theme,
};

/// Each child of a staggering parent comes in this long after the one before.
const STAGGER: f32 = 0.035;

/// An icon pops in this long after the row it comes in with.
const POP_AFTER: f32 = 0.07;

/// How long the pointer rests before a tooltip shows.
const TOOLTIP_DELAY: std::time::Duration = std::time::Duration::from_millis(600);

/// The evdev code of the left button.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
/// Fingers on a pressed group make a step of every this many pixels.
const FINGER_STEP: f32 = 30.0;

/// An element's id: its key, or its place under its parent, under its
/// parent's id. Stable while the element is where it was.
pub type Id = u64;

const ROOT: Id = 0x9e37_79b9_7f4a_7c15;
/// What roaming elements' ids come from, rather than their parents'.
const ROAMING: Id = 0x2545_f491_4f6c_dd1d;

/// The id of `child`, at `index` in a parent of id `parent`: from the
/// parent's and its key, or its place without one; one that roams, from
/// its key alone.
pub(super) fn child_id<M>(parent: Id, child: &El<M>, index: usize) -> Id {
    match child.key {
        Some(key) if child.roams => mix(ROAMING, key),
        key => mix(parent, key.unwrap_or(index as u64 ^ 0x5bd1_e995)),
    }
}

/// What an element is, for accessibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Group,
    Text,
    Button,
    Toggle,
    Slider,
    List,
    /// A window onto more than fits, scrolled.
    Scroll,
    ListItem,
    TextField,
    Card,
    Tile,
    Menu,
    MenuItem,
    Tooltip,
}

/// An element after layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: Id,
    pub rect: Rect,
    pub role: Role,
    pub parent: Option<usize>,
    /// It takes the pointer: buttons and the like.
    pub interactive: bool,
    /// The keyboard reaches it.
    pub focusable: bool,
    /// Where it shows, inside a list it scrolls in.
    pub clip: Option<Rect>,
}

/// What an element keeps between rebuilds.
#[derive(Clone, Debug)]
pub struct State {
    pub hover: Spring,
    pub press: Spring,
    pub focus: Spring,
    /// For a toggle's thumb, a slider's handle and the like.
    pub value: Spring,
    /// Seconds into a pulse, while the element waits on something.
    pub phase: f32,
    /// Its springs were set from a description once: after that they move
    /// to new values rather than jump.
    pub known: bool,
    /// A list's: how far it is scrolled, its fling's speed and whether it
    /// flings, when fingers last touched it, how far it can scroll, and the
    /// row the pointer is on.
    pub scroll: Spring,
    pub fling: f32,
    pub flinging: bool,
    pub touched: f64,
    pub max_scroll: f32,
    /// A scroll's: how far it was when what it holds was last laid out.
    pub laid_scroll: f32,
    pub hover_row: Option<usize>,
    /// A field's list of times, open: the hour the field held when last
    /// seen, for the light to follow one typed in.
    pub seen_hour: Option<usize>,
    /// Where in its scrollbar's thumb the pointer holds it, while it drags it.
    pub grab: Option<f32>,
    /// Its scrollbar: how much of it shows, how wide it is, and when the
    /// list last scrolled.
    pub bar_shown: Spring,
    pub bar_wide: Spring,
    pub bar_at: f64,
    /// A keyed list's: its rows that move or fade, by key; the keys it had
    /// when last described, and whether it was ever described.
    pub rows: HashMap<u64, RowMotion>,
    pub keys: Vec<u64>,
    pub keyed: bool,
    /// A row's: how much of it shows as it comes in or fades away, and
    /// whether it is already gone, to be seen but not touched.
    pub fade: f32,
    pub ghost: bool,
    /// A field's: whether it is being edited, its cursor and selection, how
    /// far its text is scrolled, whether its caret shows, when it was last
    /// touched, its last click (when and where) and Caps Lock.
    pub editing: bool,
    pub edit: super::edit::Edit,
    /// A field's text as edited since its last description: keys come
    /// faster than the shell describes it anew, and each goes on from the
    /// last.
    pub typed: Option<String>,
    pub scroll_x: f32,
    pub caret_on: bool,
    pub activity: f64,
    pub clicked: (f64, f32),
    pub caps: bool,
    /// How far it has come in, when its parent staggers its children, and
    /// how long it still waits before it starts.
    pub appear: Spring,
    pub wait: f32,
    /// Rolling text: what it says, what it said before, and how far the
    /// roll from the one to the other has come.
    pub text: String,
    pub was: Option<String>,
    pub roll: Spring,
    /// An icon's size as it pops in or bounces, and how long it still waits
    /// to pop.
    pub pop: Spring,
    pub pop_wait: f32,
    /// A pressed group's: the fingers' pixels not yet a step.
    pub wheel: f32,
    /// A gliding element's place as it shows, x, y, width and height, and
    /// whether it was ever placed.
    pub place: [Spring; 4],
    pub placed: bool,
    /// A stretch of the day's: where its ends show, as shares of the day.
    pub ends: [Spring; 2],
}

impl Default for State {
    fn default() -> Self {
        Self {
            hover: Spring::new(0.0),
            press: Spring::new(0.0),
            focus: Spring::new(0.0),
            value: Spring::new(0.0),
            phase: 0.0,
            known: false,
            scroll: Spring::pixels(0.0),
            fling: 0.0,
            flinging: false,
            touched: 0.0,
            max_scroll: 0.0,
            laid_scroll: 0.0,
            hover_row: None,
            seen_hour: None,
            grab: None,
            bar_shown: Spring::new(BAR_REST),
            bar_wide: Spring::new(0.0),
            bar_at: f64::NEG_INFINITY,
            rows: HashMap::new(),
            keys: Vec::new(),
            keyed: false,
            fade: 1.0,
            ghost: false,
            editing: false,
            typed: None,
            edit: super::edit::Edit::default(),
            scroll_x: 0.0,
            caret_on: true,
            activity: 0.0,
            clicked: (0.0, 0.0),
            caps: false,
            appear: Spring::new(1.0),
            wait: 0.0,
            text: String::new(),
            was: None,
            roll: Spring::new(1.0),
            pop: Spring::new(1.0),
            pop_wait: 0.0,
            wheel: 0.0,
            place: [Spring::pixels(0.0); 4],
            placed: false,
            ends: [Spring::new(0.0); 2],
        }
    }
}

/// A keyed list's row on its way: where it shows down the list, unscrolled,
/// how much of it, its place in the list, and whether it is gone already.
#[derive(Clone, Copy, Debug)]
pub struct RowMotion {
    pub y: Spring,
    pub shown: Spring,
    pub at: usize,
    pub ghost: bool,
}

/// A scrollbar at rest shows this much; on a list pointed at or scrolled,
/// more, and most held or with the pointer in its lane.
pub const BAR_REST: f32 = 0.25;

impl State {
    fn springs(&mut self) -> [&mut Spring; 4] {
        [&mut self.hover, &mut self.press, &mut self.focus, &mut self.value]
    }
}

/// What came of input: the shell's messages, and whether anything shows a
/// change.
pub struct Response<M> {
    pub messages: Vec<M>,
    pub redraw: bool,
    /// Ask for a frame this long from now, with none before: a tooltip
    /// waiting to show.
    pub wake: Option<std::time::Duration>,
    /// Escape went unused here: the shell unwinds a level.
    pub escaped: bool,
    /// Text to put on the clipboard.
    pub copy: Option<String>,
    /// The clipboard's text is wanted, to come back as `Input::Paste`.
    pub paste: bool,
}

pub struct Tree<M> {
    el: Option<El<M>>,
    nodes: Vec<Node>,
    states: HashMap<Id, State>,
    /// Text laid out, by element.
    paragraphs: HashMap<Id, Vec<Paragraph>>,
    /// The last view laid out for, and whether the description changed since.
    view: Option<View>,
    stale: bool,
    pub hovered: Option<Id>,
    pub pressed: Option<Id>,
    /// Where the last press was, across: which part of a tile it hit.
    press_x: f32,
    press_y: f32,
    /// What the pointer drags now, if anything.
    dragging: Option<drag::Dragging>,
    /// Elements waiting on something, which pulse meanwhile.
    pending: HashSet<Id>,
    /// The tooltip the pointer rests on, and since when (monotonic seconds).
    tip: Option<(Id, f64)>,
    pub focus: Option<Id>,
    /// The focus ring shows: a key was pressed since the last click.
    pub focus_visible: bool,
    /// The modifiers as the last key had them: Shift for a click.
    mods: crate::input::Mods,
    /// The focused field's next blink.
    blink_in: Option<std::time::Duration>,
    /// Something new came in at the last layout and waits its turn: it
    /// wants frames even where nothing else moves.
    arrived: bool,
    /// The menu open now, and whether the release of the press that closed
    /// one is still to come, to be swallowed.
    menu_open: Option<Id>,
    swallow_release: bool,
    /// What fields focus moved off sent, and drop zones a drag went over or
    /// off, for the input that did it.
    left: Vec<M>,
    /// The theme of the last layout, for what input measures.
    theme: Theme,
    /// Its tooltips show on another surface: painting leaves them out.
    tips_apart: bool,
    /// Where its top left is laid out at: a panel's content sits where the
    /// panel will be.
    origin: (f32, f32),
    /// Where the pointer is on it, if it is.
    pointer: Option<(f32, f32)>,
    /// The rows lists had built before the description was new, by list,
    /// and whether it is new since the lists were last built.
    spare: HashMap<Id, Vec<(u64, El<M>)>>,
    /// Where each node was last laid out: scrolls move what they hold
    /// from there.
    laid: Vec<Rect>,
    /// The nodes are of the description as it is: laid out since it was set.
    laid_out: bool,
    /// What glided and is gone, fading where it was.
    leaving: Vec<leaving::Leaving<M>>,
    /// How far the scrolls each node is in had gone when it was laid out:
    /// what glides heads for the place unscrolled, and a scroll never sets
    /// it gliding.
    unscroll: Vec<f32>,
    described: bool,
    /// A scrollbar fades once it has rested a while: a frame then.
    bar_wake: Option<std::time::Duration>,
}

impl<M> Default for Tree<M> {
    fn default() -> Self {
        Self {
            el: None,
            nodes: Vec::new(),
            states: HashMap::new(),
            paragraphs: HashMap::new(),
            view: None,
            stale: true,
            hovered: None,
            pressed: None,
            press_x: 0.0,
            press_y: 0.0,
            dragging: None,
            tip: None,
            tips_apart: false,
            focus: None,
            focus_visible: false,
            pending: HashSet::new(),
            mods: crate::input::Mods::default(),
            blink_in: None,
            arrived: false,
            menu_open: None,
            swallow_release: false,
            left: Vec::new(),
            theme: Theme::default(),
            origin: (0.0, 0.0),
            pointer: None,
            spare: HashMap::new(),
            laid: Vec::new(),
            laid_out: false,
            leaving: Vec::new(),
            unscroll: Vec::new(),
            described: false,
            bar_wake: None,
        }
    }
}

/// Walks `el` in pre-order with each element's id and its parent's index.
fn walk<'a, M>(el: &'a El<M>, id: Id, parent: Option<usize>, out: &mut Vec<(&'a El<M>, Id, Option<usize>)>) {
    let here = out.len();
    out.push((el, id, parent));
    for (index, child) in el.children.iter().enumerate() {
        walk(child, child_id(id, child, index), Some(here), out);
    }
}

/// The rows each list in `el` has built, taken out by its id, with their
/// keys; a list that has built none keeps what was taken before.
fn harvest<M>(el: &mut El<M>, id: Id, out: &mut HashMap<Id, Vec<(u64, El<M>)>>) {
    if let Kind::List(list) = &mut el.kind {
        if !el.children.is_empty() {
            let keys = std::mem::take(&mut list.shown_keys);
            out.insert(id, keys.into_iter().zip(std::mem::take(&mut el.children)).collect());
        }
        return;
    }
    for (index, child) in el.children.iter_mut().enumerate() {
        harvest(child, child_id(id, child, index), out);
    }
}

fn mix(parent: Id, name: u64) -> Id {
    let mut x = parent ^ name.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl<M: Clone> Tree<M> {
    /// The shell's new description: laid out before the next paint.
    pub fn set(&mut self, el: El<M>) {
        // What glided and is gone, as it showed, to fade where it was.
        let leaving = self.leaving_for(&el);
        // The rows its lists had built, for those gone to fade away.
        if let Some(mut old) = self.el.take() {
            harvest(&mut old, ROOT, &mut self.spare);
            self.keep_leaving(&mut old, leaving);
        }
        self.el = Some(el);
        self.laid_out = false;
        self.stale = true;
        self.described = true;
        for state in self.states.values_mut() {
            state.typed = None;
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn state(&self, id: Id) -> Option<&State> {
        self.states.get(&id)
    }

    /// Lays out with its top left at `x`, `y` from now on.
    pub fn set_origin(&mut self, x: f32, y: f32) {
        if self.origin != (x, y) {
            self.origin = (x, y);
            self.stale = true;
        }
    }

    /// The rect of the element keyed `key`, after layout.
    pub fn rect_of(&self, key: impl std::hash::Hash) -> Option<Rect> {
        self.node_of(key).map(|node| node.rect)
    }

    /// Whether the element keyed `key` is currently hovered.
    pub fn is_hovered(&self, key: impl std::hash::Hash) -> bool {
        self.hovered.is_some() && self.node_of(key).is_some_and(|node| Some(node.id) == self.hovered)
    }
    /// Where the element keyed `key` shows now: gliding, on its way there.
    pub fn shown_of(&self, key: impl std::hash::Hash) -> Option<Rect> {
        let id = self.node_of(key)?.id;
        let at = self.nodes.iter().position(|node| node.id == id)?;
        self.shown_rects().get(at).copied()
    }

    /// The displayed rects of the direct children of the element keyed `key`.
    pub fn child_rects_of(&self, key: impl std::hash::Hash) -> Vec<Rect> {
        let Some(id) = self.node_of(key).map(|node| node.id) else {
            return Vec::new();
        };
        let Some(parent_idx) = self.nodes.iter().position(|node| node.id == id) else {
            return Vec::new();
        };
        let shown = self.shown_rects();
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent == Some(parent_idx))
            .filter_map(|(idx, _)| shown.get(idx).copied())
            .collect()
    }

    /// The keys to the element keyed `key`: a field edited from now on,
    /// typed on from the end of what it holds.
    pub fn focus_key(&mut self, key: impl std::hash::Hash) {
        if let Some(id) = self.node_of(key).map(|node| node.id) {
            self.move_focus(Some(id));
            if let Some(end) = self.field(id).map(|(field, _)| field.text.len()) {
                self.set_spring(Some(id), |state| state.edit = crate::el::edit::Edit::at(end));
            }
        }
    }

    /// The element keyed `key` brought into view in each scroll it is in.
    pub fn bring_into_view(&mut self, key: impl std::hash::Hash) {
        if let Some(id) = self.node_of(key).map(|node| node.id) {
            self.reveal(id);
        }
    }

    /// The state of the element keyed `key`.
    pub fn state_of(&self, key: impl std::hash::Hash) -> Option<&State> {
        self.node_of(key).and_then(|node| self.states.get(&node.id))
    }

    fn node_of(&self, key: impl std::hash::Hash) -> Option<&Node> {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        let wanted = Some(hasher.finish());
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let at = all.iter().position(|(el, _, _)| el.key == wanted)?;
        self.nodes.get(at)
    }

    /// Whether layout has to run for `view`.
    pub fn needs_layout(&self, view: &View) -> bool {
        self.stale || self.view.as_ref() != Some(view)
    }

    /// Its tooltips show on another surface, as a bar's do below it: painting
    /// leaves them out, and `paint_tips` draws them there.
    pub fn tips_apart(&mut self) {
        self.tips_apart = true;
    }

    fn tip_states(&self) -> impl Iterator<Item = &State> {
        self.nodes
            .iter()
            .filter(|node| node.role == Role::Tooltip)
            .filter_map(|node| self.states.get(&node.id))
    }

    /// Whether a tooltip is to be seen: the pointer rests on one, or one is
    /// Whether a pointer button is held on an element in this tree.
    pub fn held(&self) -> bool {
        self.pressed.is_some()
    }

    /// in sight or fading.
    pub fn tip_seen(&self) -> bool {
        self.tip.is_some()
            || self
                .tip_states()
                .any(|state| state.value.value > 0.0 || state.value.is_moving())
    }

    /// A tooltip shows once the pointer has rested long enough: at `now`,
    /// monotonic seconds. Update does it; so can the surface it shows on.
    pub fn show_due_tip(&mut self, now: f64) {
        if let Some((id, since)) = self.tip
            && now - since >= TOOLTIP_DELAY.as_secs_f64() - 0.01
            && let Some(state) = self.states.get_mut(&id)
        {
            state.value.to(1.0);
        }
    }

    /// Whether a tooltip fades in or out now.
    pub fn tip_moving(&self) -> bool {
        self.tip_states().any(|state| state.value.is_moving())
    }

    /// The tooltips as painting would, `dx`, `dy` on: where the surface they
    /// show on is, from this one.
    pub fn paint_tips(&self, frame: &mut Frame, theme: &Theme, dx: f32, dy: f32) {
        let view = frame.view();
        let bounds = Rect::new(0.0, 0.0, view.width, view.height);
        for node in self.nodes.iter().filter(|node| node.role == Role::Tooltip) {
            if let (Some(state), Some([paragraph, ..])) = (
                self.states.get(&node.id),
                self.paragraphs.get(&node.id).map(Vec::as_slice),
            ) {
                let rect = Rect::new(node.rect.x + dx, node.rect.y + dy, node.rect.w, node.rect.h);
                kinds::paint_tooltip(rect, bounds, state, paragraph, frame, theme);
            }
        }
    }

    /// Tooltips on a vertical side strip beside a left or right vertical bar.
    pub fn paint_tips_side(&self, frame: &mut Frame, theme: &Theme, from_left: bool, dy: f32) {
        let view = frame.view();
        let bounds = Rect::new(0.0, 0.0, view.width, view.height);
        for node in self.nodes.iter().filter(|node| node.role == Role::Tooltip) {
            if let (Some(state), Some([paragraph, ..])) = (
                self.states.get(&node.id),
                self.paragraphs.get(&node.id).map(Vec::as_slice),
            ) {
                let rect = Rect::new(node.rect.x, node.rect.y + dy, node.rect.w, node.rect.h);
                kinds::paint_tooltip_side(rect, bounds, from_left, state, paragraph, frame, theme);
            }
        }
    }

    /// How many tooltips show now, more than half faded in.
    pub fn tooltips_shown(&self) -> usize {
        self.nodes
            .iter()
            .filter(|node| node.role == Role::Tooltip)
            .filter(|node| self.states.get(&node.id).is_some_and(|s| s.value.value > 0.5))
            .count()
    }

    /// Moves every spring `dt` seconds on. True while one still moves.
    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        self.arrived = false;
        // Without motion, nothing waits its turn either.
        let off = theme.motion.mode == crate::motion::Mode::Off;
        let feel = theme.motion.feel(Part::Micro);
        let content = theme.motion.feel(Part::Content);
        // Digits roll and gliding elements slide in and settle, never past
        // their place. Icons pop on a bouncy spring, but for reduced and off
        // motion.
        let mut settled = feel;
        settled.params.damping = settled.params.damping.max(1.0);
        let mut pop = feel;
        pop.params = crate::motion::Preset::Bouncy.params();
        if theme.motion.mode == crate::motion::Mode::Reduced {
            pop.params.damping = 1.0;
        }
        let mut moving = false;
        // What waits its turn to come in, and what comes in or rolls.
        for state in self.states.values_mut() {
            if state.appear.target < 1.0 {
                if state.wait > 0.0 && !off {
                    state.wait -= dt;
                    moving = true;
                } else {
                    state.appear.to(1.0);
                }
            }
            moving |= state.appear.step(dt, &content);
            moving |= state.roll.step(dt, &settled);
            for end in &mut state.ends {
                moving |= end.step(dt, &feel);
            }
            if state.pop.target < 1.0 {
                if state.pop_wait > 0.0 && !off {
                    state.pop_wait -= dt;
                    moving = true;
                } else {
                    state.pop.to(1.0);
                }
            }
            moving |= state.pop.step(dt, &pop);
            for spring in &mut state.place {
                moving |= spring.step(dt, &settled);
            }
        }
        self.show_due_tip(now);
        // What waits pulses, and keeps frames coming while it does.
        for id in &self.pending {
            if let Some(state) = self.states.get_mut(id) {
                state.phase += dt;
                moving = true;
            }
        }
        for state in self.states.values_mut() {
            for spring in state.springs() {
                moving |= spring.step(dt, &feel);
            }
        }
        moving |= self.update_lists(dt, now, theme);
        moving |= self.update_leaving(dt, theme);
        self.blink_in = self.blink(now);
        moving
    }

    /// How long until a frame is wanted though nothing moves: at once for
    /// what has just come in, else a blink, or a scrollbar's fade.
    pub fn wake(&self) -> Option<std::time::Duration> {
        if self.arrived {
            return Some(std::time::Duration::ZERO);
        }
        match (self.blink_in, self.bar_wake) {
            (Some(blink), Some(bar)) => Some(blink.min(bar)),
            (blink, bar) => blink.or(bar),
        }
    }

    /// Lays the description out for `view`, text at its scale.
    /// Natural `(width, height)` of the current root element within `max_width`,
    /// using real text and element metrics.
    pub fn measure_natural(&self, max_width: f32, scale: f32, text: &mut Text, theme: &Theme) -> Option<(f32, f32)> {
        let el = self.el.as_ref()?;
        let mut measure = |el: &El<M>, max: Option<f32>| kinds::measure(el, max, text, theme, scale);
        Some(layout::natural(el, Some(max_width), &mut measure))
    }

    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme) {
        let scale = view.scale;
        let space = Rect::new(self.origin.0, self.origin.1, view.width, view.height);
        self.layout_with(space, &mut |el: &El<M>, max| {
            kinds::measure(el, max, text, theme, scale)
        });
        // Lists build the rows now in view, and all is laid out again.
        if self.has_lists() {
            self.expand_lists();
            self.layout_with(space, &mut |el: &El<M>, max| {
                kinds::measure(el, max, text, theme, scale)
            });
        }
        // Text laid out once more, at the width it got.
        self.paragraphs.clear();
        if let Some(el) = &self.el {
            let mut all = Vec::new();
            walk(el, ROOT, None, &mut all);
            for ((el, id, _), node) in all.iter().zip(&self.nodes) {
                let laid = kinds::paragraphs(el, node.rect, self.states.get(id), text, theme, scale);
                if !laid.is_empty() {
                    self.paragraphs.insert(*id, laid);
                }
            }
        }
        self.theme = theme.clone();
        self.settle_fields();
        self.view = Some(*view);
        self.stale = false;
    }

    /// Layout with any measure: for tests, which have no fonts to ask.
    pub fn layout_with(&mut self, space: Rect, measure: &mut impl layout::Measure<M>) {
        self.nodes.clear();
        let Some(el) = &self.el else { return };
        let rects = layout::layout(el, space, measure);
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        // Laid out before: what glides and is new comes in, rather than at
        // the first layout, when all is new.
        let first = self.laid.is_empty();
        let mut seen = HashSet::new();
        self.pending.clear();
        // What each element lets its children show in.
        let mut clips: Vec<Option<Rect>> = Vec::with_capacity(rects.len());
        // New children of a staggering parent, counted to give each its turn.
        let mut turns: HashMap<usize, usize> = HashMap::new();
        let staggers: Vec<bool> = all.iter().map(|(el, _, _)| el.stagger).collect();
        let mut unscroll: Vec<f32> = Vec::with_capacity(all.len());
        for (_, _, parent) in &all {
            let parent = parent.map_or(0.0, |parent| {
                unscroll[parent]
                    + match &all[parent].0.kind {
                        Kind::Scroll(scroll) => scroll.scroll,
                        _ => 0.0,
                    }
            });
            unscroll.push(parent);
        }
        // What is coming in now, and after how long: a staggered child, and
        // all that is new inside it.
        let mut entering: Vec<Option<f32>> = Vec::with_capacity(staggers.len());
        // Rows already gone, and all inside them: seen, not touched.
        let mut inert: Vec<bool> = Vec::with_capacity(staggers.len());
        // How far each scroll goes: its child's height past its own window.
        let reach: Vec<Option<f32>> = all
            .iter()
            .enumerate()
            .map(|(at, (el, _, _))| match &el.kind {
                Kind::Scroll(_) if !el.children.is_empty() => {
                    let window = rects[at].h - el.padding.vertical();
                    Some((rects.get(at + 1).map_or(0.0, |child| child.h) - window).max(0.0))
                }
                Kind::Scroll(_) => Some(0.0),
                _ => None,
            })
            .collect();
        for ((((el, id, parent), rect), reach), up) in
            all.into_iter().zip(rects).zip(reach).zip(unscroll.iter().copied())
        {
            let fresh = !self.states.contains_key(&id);
            let clip = parent.and_then(|parent| clips[parent]);
            clips.push(match &el.kind {
                Kind::List(_) | Kind::Scroll(_) => Some(clip.map_or(rect, |clip| clip.intersect(&rect))),
                _ => clip,
            });
            seen.insert(id);
            let state = self.states.entry(id).or_default();
            if let Some(reach) = reach {
                state.max_scroll = reach;
            }
            let gone = state.ghost || parent.is_some_and(|parent| inert[parent]);
            inert.push(gone);
            if el.glide {
                // Placed the first time; from there on, it glides.
                let placed = state.placed;
                for (spring, to) in state.place.iter_mut().zip([rect.x, rect.y + up, rect.w, rect.h]) {
                    if placed {
                        spring.to(to);
                        // Sent somewhere new: it moves from the next frame.
                        self.arrived |= spring.is_moving();
                    } else {
                        spring.snap(to);
                    }
                }
                state.placed = true;
            }
            let mut comes = None;
            if fresh && let Some(parent) = parent.filter(|parent| staggers[*parent]) {
                let turn = turns.entry(parent).or_insert(0);
                state.appear.snap(0.0);
                state.wait = *turn as f32 * STAGGER;
                *turn += 1;
                comes = Some(state.wait);
            } else if fresh && el.glide && !first {
                // New among what was there: it comes in where it is laid.
                state.appear.snap(0.0);
                state.wait = 0.0;
                comes = Some(0.0);
            } else if fresh {
                comes = parent.and_then(|parent| entering[parent]);
            }
            entering.push(comes);
            self.arrived |= comes.is_some();
            // Icons pop in a little after what holds them.
            if let Some(wait) = comes
                && matches!(el.kind, Kind::Icon { .. } | Kind::Tile(_))
            {
                state.pop.snap(0.35);
                state.pop_wait = wait + POP_AFTER;
            }
            // What it set moving moves from the next frame: one is asked for.
            self.arrived |= kinds::settle(&el.kind, state);
            if kinds::pending(&el.kind) {
                // It pulses from the next frame on: one is asked for.
                self.pending.insert(id);
                self.arrived = true;
            } else {
                state.phase = 0.0;
            }
            self.nodes.push(Node {
                id,
                rect,
                role: kinds::role(&el.kind),
                parent,
                interactive: kinds::interactive(&el.kind) && !gone,
                focusable: kinds::focusable(&el.kind) && !gone,
                clip,
            });
        }
        self.laid = self.nodes.iter().map(|node| node.rect).collect();
        self.laid_out = true;
        self.follow_typed_time();
        self.unscroll = unscroll;
        // What is gone forgets its state.
        self.states.retain(|id, _| seen.contains(id));
        if self.hovered.is_some_and(|id| !seen.contains(&id)) {
            self.hovered = None;
        }
        if self.pressed.is_some_and(|id| !seen.contains(&id)) {
            self.pressed = None;
        }
        if self
            .focus
            .is_some_and(|id| !self.nodes.iter().any(|node| node.id == id && node.focusable))
        {
            self.focus = None;
        }
        // Another element may be where the pointer rests now, as when a list
        // scrolled under it: that one is hovered, and takes the wheel.
        if let Some((x, y)) = self.pointer {
            let now = self.hit(x, y);
            if now != self.hovered {
                self.hover_between(self.hovered, now);
                if let Some(id) = now {
                    self.list_hover(id, Some(y));
                }
                self.hovered = now;
            } else if let Some(id) = now {
                // The same list, its rows changed under the pointer.
                self.list_hover(id, Some(y));
            }
        }
    }

    /// The topmost element that takes the pointer at `x`, `y`.
    pub fn hit(&self, x: f32, y: f32) -> Option<Id> {
        self.nodes
            .iter()
            .rev()
            .find(|node| {
                node.interactive && node.rect.contains(x, y) && node.clip.is_none_or(|clip| clip.contains(x, y))
            })
            .map(|node| node.id)
    }

    /// Takes `input`: what it hovers and presses changes, and the shell
    /// hears what the elements make of it.
    pub fn input(&mut self, input: &Input) -> Response<M> {
        let mut redraw = false;
        let mut escaped = false;
        let mut wake = None;
        let mut copy = None;
        let mut paste = false;
        let mut messages = Vec::new();
        match input {
            Input::PointerEnter { x, y } | Input::PointerMove { x, y } => self.pointer = Some((*x, *y)),
            Input::PointerLeave => self.pointer = None,
            _ => {}
        }
        // A scrollbar the pointer came to, or left, shows so from now.
        redraw |= self.bar_aim(crate::app::monotonic());
        // An open menu takes all input; the release of the press that
        // closed one is swallowed.
        let theme = self.theme.clone();
        if let Some((menu_messages, menu_redraw)) = self.menu_input(input, &theme) {
            messages = menu_messages;
            redraw = menu_redraw;
        } else if self.swallow_release && matches!(input, Input::Release { .. }) {
            self.swallow_release = false;
            let pressed = self.pressed.take();
            self.set_spring(pressed, |s| s.press.to(0.0));
            redraw = true;
        } else {
            match input {
                Input::PointerEnter { x, y } | Input::PointerMove { x, y } => {
                    // Something taken by the pointer follows it.
                    redraw |= self.drag_move(*x, *y);
                    // Dragging a slider: its value follows the pointer. In a field,
                    // the selection does.
                    if let Some(change) = self.pressed.and_then(|id| self.slide_to(id, *x)) {
                        messages.push(change);
                    }
                    if let Some(change) = self.pressed.and_then(|id| self.day_to(id, *x)) {
                        messages.push(change);
                    }
                    if let Some(id) = self.pressed.filter(|id| self.field(*id).is_some()) {
                        self.field_drag(id, *x);
                        redraw = true;
                    }
                    // A list's thumb held: the list follows it.
                    if let Some(id) = self.pressed
                        && self.bar_drag(id, *y)
                    {
                        self.stale = true;
                        redraw = true;
                    }
                    let now = self.hit(*x, *y);
                    if let Some(id) = now {
                        redraw |= self.list_hover(id, Some(*y));
                    }
                    if now != self.hovered {
                        if let Some(gone) = self.hovered {
                            self.list_hover(gone, None);
                        }
                        self.hover_between(self.hovered, now);
                        self.hovered = now;
                        redraw = true;
                        wake = self.rest_on(now);
                    }
                }
                Input::PointerLeave => {
                    let gone = self.hovered.take();
                    self.hover_between(gone, None);
                    self.rest_on(None);
                    redraw = true;
                }
                Input::Press { button: BTN_LEFT, x, y } => {
                    // A click focuses without a ring.
                    self.focus_visible = false;
                    self.move_focus(self.hovered);
                    self.press_x = *x;
                    self.press_y = *y;
                    // A click puts a tooltip away until the pointer rests again.
                    self.rest_on(None);
                    redraw = true;
                    if let Some(id) = self.hovered {
                        self.pressed = Some(id);
                        self.set_spring(Some(id), |s| s.press.to(1.0));
                        redraw = true;
                        messages.extend(self.slide_to(id, *x));
                        messages.extend(self.day_press(id, *x));
                        if self.bar_press(id, *x, *y) {
                            self.stale = true;
                        }
                        if self.field(id).is_some() {
                            let shift = self.mods.shift;
                            self.field_press(id, *x, shift);
                        }
                    }
                }
                Input::Release { button: BTN_LEFT, x, y } => {
                    if let Some(id) = self.pressed.take() {
                        self.set_spring(Some(id), |s| s.press.to(0.0));
                        redraw = true;
                        // A click is a press and a release on the same
                        // element; a list's thumb let go is none.
                        let dragged = self.bar_release(id);
                        let dropped = self.dragging.is_some();
                        messages.extend(self.drag_release());
                        if !dragged && !dropped && self.hit(*x, *y) == Some(id) {
                            let more = self.more_at(id, self.press_x);
                            messages.extend(self.activate(id, more));
                            messages.extend(self.list_click(id, *y));
                            if self.opens(id) {
                                self.open_menu(id);
                            }
                        }
                    }
                }
                Input::Release {
                    button: button @ (BTN_MIDDLE | BTN_RIGHT),
                    x,
                    y,
                } => {
                    // The other buttons go to a pressed group, as a click does.
                    if let Some(id) = self.hovered.filter(|id| self.hit(*x, *y) == Some(*id))
                        && let Some(press) = self.press_el(id)
                    {
                        let sent = if *button == BTN_MIDDLE {
                            press.on_middle.clone()
                        } else {
                            press.on_secondary.clone()
                        };
                        messages.extend(sent);
                    }
                }
                Input::Scroll(scroll) if self.wheel_target().is_some() => {
                    let id = self.wheel_target().expect("checked");
                    messages.extend(self.press_scroll(id, scroll));
                }
                Input::Scroll(scroll) => {
                    if let Some(id) = self.hovered
                        && let Some((slider, track)) = self.slider(id)
                    {
                        // Up and right is more. A wheel goes by steps, fingers by
                        // the pixel along the track.
                        let by = if scroll.steps_y != 0.0 || scroll.steps_x != 0.0 {
                            (scroll.steps_x - scroll.steps_y) * slider.step.max((slider.max - slider.min) / 100.0)
                        } else {
                            (scroll.x - scroll.y) / track.w.max(1.0) * (slider.max - slider.min)
                        };
                        let value = slider.fit(slider.value + by);
                        if value != slider.value
                            && let Some(change) = &slider.on_change
                        {
                            messages.push(change(value));
                        }
                    } else if let Some(id) = self.list_under()
                        && self.list_scroll(id, scroll)
                    {
                        self.stale = true;
                        redraw = true;
                    }
                }
                Input::Paste(text) => {
                    if let Some(id) = self.focus.filter(|id| self.field(*id).is_some()) {
                        messages.extend(self.field_paste(id, text));
                        redraw = true;
                    }
                }
                Input::Key(key)
                    if key.state != KeyState::Released
                        && self.focus.is_some_and(|id| self.field(id).is_some())
                        && {
                            // A field takes its keys first; what it passes on goes on below.
                            let id = self.focus.expect("checked");
                            self.mods = key.mods;
                            let out = self.field_key(id, key);
                            messages.extend(out.message);
                            copy = out.copy;
                            paste = out.paste;
                            redraw = true;
                            !out.passed
                        } => {}
                Input::Key(key) if key.state != KeyState::Released => {
                    redraw = true;
                    self.mods = key.mods;
                    let was_visible = self.focus_visible;
                    self.focus_visible = true;
                    let on_menu = self.focus.filter(|id| self.opens(*id));
                    let on_list = self.focus.filter(|id| self.list(*id).is_some());
                    if let Some(id) = on_menu
                        && matches!(
                            key.keysym,
                            Keysym::Down | Keysym::Return | Keysym::KP_Enter | Keysym::space
                        )
                    {
                        self.open_menu(id);
                    } else if let Some(id) = on_list
                        && let Some(change) = self.list_key(id, key.keysym)
                    {
                        messages.push(change);
                    } else if let Some(change) = self.focus.and_then(|id| self.arrows_key(id, key.keysym)) {
                        messages.push(change);
                    } else if let Some(out) = self.focus.and_then(|id| self.day_key(id, key)) {
                        messages.extend(out);
                    } else if let Some(change) = self.focus.and_then(|id| self.slider_key(id, key.keysym)) {
                        messages.push(change);
                    } else {
                        match key.keysym {
                            Keysym::Tab if !key.mods.shift => self.step_focus(1, false),
                            Keysym::Tab | Keysym::ISO_Left_Tab => self.step_focus(-1, false),
                            Keysym::Right | Keysym::Down => self.step_focus(1, true),
                            Keysym::Left | Keysym::Up => self.step_focus(-1, true),
                            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                                // Shift+Return goes into a tile's details.
                                if let Some(id) = self.focus {
                                    messages.extend(self.activate(id, key.mods.shift));
                                }
                            }
                            // Escape puts back what is being dragged before anything else.
                            Keysym::Escape => escaped = !self.drag_cancel(),
                            _ => {}
                        }
                    }
                    if !was_visible {
                        let focus = self.focus;
                        self.set_spring(focus, |s| s.focus.to(1.0));
                    }
                }
                Input::KeyboardLeave => {
                    self.focus_visible = false;
                    let focus = self.focus;
                    self.set_spring(focus, |s| s.focus.to(0.0));
                    redraw = true;
                }
                _ => {}
            }
        }
        messages.append(&mut self.left);
        Response {
            messages,
            redraw,
            wake,
            escaped,
            copy,
            paste,
        }
    }

    /// The pointer now on `hovered`: the tooltip it is in, if any, starts its
    /// wait, and the one it left goes. The wait, where one starts.
    fn rest_on(&mut self, hovered: Option<Id>) -> Option<std::time::Duration> {
        let tip = hovered.and_then(|id| self.tooltip_of(id));
        if tip == self.tip.map(|(id, _)| id) {
            return None;
        }
        if let Some((old, _)) = self.tip.take() {
            self.set_spring(Some(old), |s| s.value.to(0.0));
        }
        let tip = tip?;
        self.tip = Some((tip, crate::app::monotonic()));
        Some(TOOLTIP_DELAY)
    }

    /// The tooltip `id` is in: itself, or the nearest one above it.
    fn tooltip_of(&self, id: Id) -> Option<Id> {
        let mut at = self.nodes.iter().position(|node| node.id == id);
        while let Some(index) = at {
            if self.nodes[index].role == Role::Tooltip {
                return Some(self.nodes[index].id);
            }
            at = self.nodes[index].parent;
        }
        None
    }

    /// Focus to `id`: its ring fades in where rings show, the old one's out.
    fn move_focus(&mut self, id: Option<Id>) {
        let old = self.focus;
        if old == id {
            return;
        }
        if let Some(leave) = old
            .and_then(|old| self.field(old))
            .and_then(|(field, _)| field.on_leave.clone())
        {
            self.left.push(leave);
        }
        self.set_spring(old, |s| {
            s.focus.to(0.0);
            s.editing = false;
        });
        let shown = if self.focus_visible { 1.0 } else { 0.0 };
        self.set_spring(id, |s| s.focus.to(shown));
        self.focus = id;
        // A field focused is a field being edited.
        if let Some(id) = id.filter(|id| self.field(*id).is_some()) {
            self.set_spring(Some(id), |s| s.editing = true);
            self.touch_field(id);
        }
    }

    /// Focus to the next (`by` 1) or the previous (-1) element that takes
    /// it; with `sibling`, only among the focused one's siblings, as arrows
    /// move in a row or a column. Tab wraps around; arrows stop at the ends.
    fn step_focus(&mut self, by: i32, sibling: bool) {
        let at = self
            .focus
            .and_then(|id| self.nodes.iter().position(|node| node.id == id));
        let parent = at.and_then(|at| self.nodes[at].parent);
        let order: Vec<usize> = (0..self.nodes.len())
            .filter(|&index| self.nodes[index].focusable)
            .filter(|&index| !sibling || at.is_none() || self.nodes[index].parent == parent)
            .collect();
        if order.is_empty() {
            return;
        }
        let here = at.and_then(|at| order.iter().position(|&index| index == at));
        let next = match (here, sibling) {
            (None, _) => {
                if by > 0 {
                    0
                } else {
                    order.len() - 1
                }
            }
            (Some(here), false) => (here as i32 + by).rem_euclid(order.len() as i32) as usize,
            (Some(here), true) => (here as i32 + by).clamp(0, order.len() as i32 - 1) as usize,
        };
        let id = self.nodes[order[next]].id;
        self.move_focus(Some(id));
        self.day_entered(id, by > 0);
        self.reveal(id);
    }

    /// Whether any list is in the description.
    fn has_lists(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| matches!(node.role, Role::List | Role::Scroll))
            || self.nodes.is_empty()
    }

    /// The element `id`, and its rect.
    fn element(&self, id: Id) -> Option<(&El<M>, Rect)> {
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let at = all.iter().position(|(_, found, _)| *found == id)?;
        Some((all[at].0, self.nodes.get(at)?.rect))
    }

    /// The slider `id`, and where its handle runs.
    fn slider(&self, id: Id) -> Option<(&SliderEl<M>, Rect)> {
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let at = all.iter().position(|(_, found, _)| *found == id)?;
        match &all[at].0.kind {
            Kind::Slider(slider) if slider.on_change.is_some() => {
                Some((slider, kinds::slider_track(slider, self.nodes.get(at)?.rect)))
            }
            _ => None,
        }
    }

    /// The slider `id` set to the value at `x`, if it is a slider and the
    /// value is new.
    fn slide_to(&self, id: Id, x: f32) -> Option<M> {
        let (slider, track) = self.slider(id)?;
        let value = kinds::slider_value_at(slider, track, x);
        let change = slider.on_change.as_ref()?;
        (value != slider.value).then(|| change(value))
    }

    /// A key on the focused slider: arrows by a step, pages by ten, Home
    /// and End to the ends.
    fn slider_key(&self, id: Id, keysym: Keysym) -> Option<M> {
        let (slider, _) = self.slider(id)?;
        let step = slider.step.max((slider.max - slider.min) / 100.0);
        let value = match keysym {
            Keysym::Right | Keysym::Up => slider.value + step,
            Keysym::Left | Keysym::Down => slider.value - step,
            Keysym::Page_Up => slider.value + 10.0 * step,
            Keysym::Page_Down => slider.value - 10.0 * step,
            Keysym::Home => slider.min,
            Keysym::End => slider.max,
            _ => return None,
        };
        let value = slider.fit(value);
        // At an end already: the key is spent all the same.
        Some((slider.on_change.as_ref()?)(value))
    }

    /// Whether `x` is on the arrow into a tile's details.
    fn more_at(&self, id: Id, x: f32) -> bool {
        let Some(el) = &self.el else { return false };
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let Some(at) = all.iter().position(|(_, found, _)| *found == id) else {
            return false;
        };
        match (&all[at].0.kind, self.nodes.get(at)) {
            (Kind::Tile(tile), Some(node)) => kinds::tile_more_at(tile, node.rect, x),
            _ => false,
        }
    }

    /// What the element `id` sends when it is used: a button's message, a
    /// tile's, or with `more` its way into details.
    fn activate(&self, id: Id, more: bool) -> Option<M> {
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let (el, _, _) = all.into_iter().find(|(_, found, _)| *found == id)?;
        match &el.kind {
            Kind::Tile(tile) if more && tile.on_more.is_some() => tile.on_more.clone(),
            Kind::Tile(tile) if !tile.pending => tile.on_press.clone(),
            super::Kind::Button { on_press, .. } => on_press.clone(),
            super::Kind::Press(press) => press.on_press.clone(),
            super::Kind::Toggle {
                on_toggle,
                pending: false,
                ..
            } => on_toggle.clone(),
            _ => None,
        }
    }

    /// The pressed group `id`, if it is one.
    fn press_el(&self, id: Id) -> Option<&super::PressEl<M>> {
        let el = self.el.as_ref()?;
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        all.into_iter().find_map(|(el, found, _)| match &el.kind {
            Kind::Press(press) if found == id => Some(press),
            _ => None,
        })
    }

    /// Where the wheel goes: the pressed group under the pointer that hears
    /// it, or the nearest one holding it that does.
    fn wheel_target(&self) -> Option<Id> {
        let mut at = self.nodes.iter().position(|node| Some(node.id) == self.hovered)?;
        loop {
            let id = self.nodes[at].id;
            if self.press_el(id).is_some_and(|press| press.on_scroll.is_some()) {
                return Some(id);
            }
            at = self.nodes[at].parent?;
        }
    }

    /// The wheel over the pressed group `id`: what it sends for the steps,
    /// up and right more. A notch is a step; fingers make one of every few
    /// pixels, what is left kept for the next.
    fn press_scroll(&mut self, id: Id, scroll: &crate::input::Scroll) -> Option<M> {
        let steps = if scroll.steps_x != 0.0 || scroll.steps_y != 0.0 {
            scroll.steps_x - scroll.steps_y
        } else {
            let state = self.states.get_mut(&id)?;
            state.wheel += scroll.x - scroll.y;
            let whole = (state.wheel / FINGER_STEP).trunc();
            state.wheel -= whole * FINGER_STEP;
            whole
        };
        if steps == 0.0 {
            return None;
        }
        let on_scroll = self.press_el(id)?.on_scroll.clone()?;
        Some(on_scroll(steps))
    }

    /// What shows the pointer on it: the element it is on, and each button
    /// that holds it, as a workspace holds its windows.
    fn hover_held(&self, id: Option<Id>) -> Vec<Id> {
        let mut held = Vec::new();
        let mut at = id.and_then(|id| self.nodes.iter().position(|node| node.id == id));
        while let Some(index) = at {
            let node = &self.nodes[index];
            if held.is_empty() || (node.role == Role::Button && node.interactive) {
                held.push(node.id);
            }
            at = node.parent;
        }
        held
    }

    /// The pointer gone from `gone` to `now`: what showed it lets go, and
    /// what shows it now lights up, what holds both staying lit.
    fn hover_between(&mut self, gone: Option<Id>, now: Option<Id>) {
        let lit = self.hover_held(now);
        for id in self.hover_held(gone) {
            if !lit.contains(&id) {
                self.set_spring(Some(id), |s| s.hover.to(0.0));
            }
        }
        for id in lit {
            self.set_spring(Some(id), |s| s.hover.to(1.0));
        }
    }

    fn set_spring(&mut self, id: Option<Id>, change: impl FnOnce(&mut State)) {
        if let Some(state) = id.and_then(|id| self.states.get_mut(&id)) {
            change(state);
        }
    }

    /// Where each element shows now: where it is, or for one that glides,
    /// where its springs have come to, unscrolled, less how far the scrolls
    /// it is in have gone; what it holds goes with it.
    pub fn shown_rects(&self) -> Vec<Rect> {
        let Some(el) = &self.el else { return Vec::new() };
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let mut carried: Vec<(f32, f32)> = Vec::with_capacity(self.nodes.len());
        let mut shown = Vec::with_capacity(self.nodes.len());
        for ((el, id, _), (at, node)) in all.iter().zip(self.nodes.iter().enumerate()) {
            let from = node.parent.map_or((0.0, 0.0), |parent| carried[parent]);
            let laid = self.laid.get(at).copied().unwrap_or(node.rect);
            let state = self.states.get(id).filter(|state| el.glide && state.placed);
            // A glide is in places unscrolled, the parent's move in it already.
            let (by, size) = match state {
                Some(state) => {
                    let [x, y, w, h] = state.place.map(|spring| spring.value);
                    let up = self.unscroll.get(at).copied().unwrap_or(0.0);
                    ((x - laid.x, y - up - laid.y), (w, h))
                }
                None => (from, (node.rect.w, node.rect.h)),
            };
            carried.push(by);
            shown.push(Rect::new(node.rect.x + by.0, node.rect.y + by.1, size.0, size.1));
        }
        shown
    }

    /// Paints every element, the state only read.
    pub fn paint(&self, frame: &mut Frame, theme: &Theme) {
        let Some(el) = &self.el else { return };
        let mut all = Vec::new();
        walk(el, ROOT, None, &mut all);
        let shown = self.shown_rects();
        // What the tree is painted inside already, as a panel's shape: every
        // element's own clip is kept inside it too.
        let outer = frame.current_clip();
        let mut clip = outer;
        let mut popups = Vec::new();
        let mut times = Vec::new();
        // How far each element has come in, its own way times its parent's:
        // as far as it has risen to its place.
        let base_alpha = frame.current_alpha();
        let base_offset = frame.offset();
        let mut risen: Vec<f32> = Vec::with_capacity(self.nodes.len());
        // What each passes on to what it holds: as much as it shows, a row
        // coming in or fading away less, and less and more again while a
        // press waits on the system, its icon and words pulsing.
        let mut passed: Vec<f32> = Vec::with_capacity(self.nodes.len());
        // A gliding element whose size is still moving clips its children to
        // its animated bounds so newly revealed text does not spill outside.
        let mut glide_clips: Vec<Option<Rect>> = Vec::with_capacity(self.nodes.len());
        for (((el, id, _), node), &rect) in all.iter().zip(&self.nodes).zip(&shown) {
            let Some(state) = self.states.get(id) else { continue };
            let focused = state.focus.value > 0.0;
            let laid = self.paragraphs.get(id).map_or(&[][..], Vec::as_slice);
            let came = state.appear.value.clamp(0.0, 1.0) * node.parent.map_or(1.0, |parent| risen[parent]);
            risen.push(came);
            let here = state.appear.value.clamp(0.0, 1.0)
                * state.fade.clamp(0.0, 1.0)
                * if self.dragged() == Some(*id) { 0.3 } else { 1.0 }
                * node.parent.map_or(1.0, |parent| passed[parent]);
            let pulse = match &el.kind {
                Kind::Press(press) if press.pending => 0.65 + 0.35 * (state.phase * std::f32::consts::TAU * 1.2).cos(),
                _ => 1.0,
            };
            passed.push(here * pulse);
            let from_glide = node.parent.and_then(|parent| glide_clips[parent]);
            let own_glide = (el.glide && (state.place[2].is_moving() || state.place[3].is_moving())).then_some(rect);
            glide_clips.push(match (from_glide, own_glide) {
                (Some(a), Some(b)) => Some(a.intersect(&b)),
                (a, b) => a.or(b),
            });
            if here < 1.0 || came < 1.0 {
                frame.alpha(base_alpha * here);
                frame.set_offset(base_offset.0, base_offset.1 + (1.0 - came) * 14.0);
            } else {
                frame.alpha(base_alpha);
                frame.set_offset(base_offset.0, base_offset.1);
            }
            let want = [outer, node.clip, from_glide]
                .into_iter()
                .flatten()
                .reduce(|a, b| a.intersect(&b));
            if want != clip {
                clip = want;
                frame.clip(clip);
            }
            kinds::paint(el, rect, state, laid, focused, frame, theme);
            // Fields and rolling text clip their own: the element's clip comes
            // back after.
            frame.clip(clip);
            if let Kind::Menu(menu) = &el.kind
                && state.value.value > 0.0
            {
                popups.push((menu, node.rect, state, laid));
            }
            // A field's list of times: its words come after the field's own.
            if let Kind::Field(field) = &el.kind
                && let Some(time) = &field.time
                && state.value.value > 0.0
            {
                times.push((time, node.rect, state, laid.get(3..).unwrap_or_default()));
            }
        }
        frame.clip(outer);
        frame.alpha(base_alpha);
        frame.set_offset(base_offset.0, base_offset.1);
        // What is leaving, over what closes up after it.
        self.paint_leaving(frame, theme);
        // Open menus over everything but tooltips.
        let bounds = self.bounds();
        for (menu, rect, state, laid) in popups {
            super::menu::paint_popup(menu, rect, bounds, state, laid, frame, theme);
        }
        for (time, rect, state, laid) in times {
            super::time::paint_popup(time, rect, bounds, state, laid, frame, theme);
        }
        // What the pointer drags, over all that.
        self.paint_drag(&all, frame, theme);
        // Tooltips last, over everything and unclipped by any enclosing panel;
        // unless they show on a separate surface.
        if self.tips_apart {
            frame.clip(outer);
            return;
        }
        frame.clip(None);
        let view = frame.view();
        let bounds = Rect::new(0.0, 0.0, view.width, view.height);
        for node in self.nodes.iter().filter(|node| node.role == Role::Tooltip) {
            if let (Some(state), Some([paragraph, ..])) = (
                self.states.get(&node.id),
                self.paragraphs.get(&node.id).map(Vec::as_slice),
            ) {
                kinds::paint_tooltip(node.rect, bounds, state, paragraph, frame, theme);
            }
        }
        frame.clip(outer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::el::{Edges, Ink, Kind, Size, Type};
    use crate::theme::Theme;

    fn measure(el: &El<()>, _: Option<f32>) -> (f32, f32) {
        match &el.kind {
            Kind::Text(text) => (text.text.len() as f32 * 7.0, 17.0),
            _ => (0.0, 0.0),
        }
    }

    fn ids(tree: &Tree<()>) -> Vec<Id> {
        tree.nodes().iter().map(|node| node.id).collect()
    }

    #[test]
    fn ids_stay_while_elements_stay_and_keys_follow_their_element() {
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(El::column(
            0.0,
            vec![El::text("a", Type::Body).key("a"), El::text("b", Type::Body).key("b")],
        ));
        tree.layout_with(space, &mut measure);
        let first = ids(&tree);
        // The same again: the same ids.
        tree.set(El::column(
            0.0,
            vec![El::text("a", Type::Body).key("a"), El::text("b", Type::Body).key("b")],
        ));
        tree.layout_with(space, &mut measure);
        assert_eq!(ids(&tree), first);
        // Swapped: each keeps its own.
        tree.set(El::column(
            0.0,
            vec![El::text("b", Type::Body).key("b"), El::text("a", Type::Body).key("a")],
        ));
        tree.layout_with(space, &mut measure);
        assert_eq!(ids(&tree), vec![first[0], first[2], first[1]]);
    }

    #[test]
    fn a_gone_element_forgets_its_state() {
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(El::column(
            0.0,
            vec![El::spacer().width(Size::Fixed(10.0)), El::text("x", Type::Body)],
        ));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.states.len(), 3);
        tree.set(El::column(0.0, vec![El::spacer()]));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.states.len(), 2);
    }

    #[test]
    fn a_pressed_group_hears_each_button_and_the_wheel() {
        use crate::input::{Scroll, ScrollSource};
        #[derive(Clone, Debug, PartialEq)]
        enum Msg {
            Click,
            Middle,
            Menu,
            Wheel(f32),
        }
        let mut tree = Tree::<Msg>::default();
        tree.set(El::row(
            0.0,
            vec![
                El::press(
                    4.0,
                    vec![El::icon("bell"), El::text("12", Type::Body)],
                    Some(Msg::Click),
                )
                .on_middle(Msg::Middle)
                .on_secondary(Msg::Menu)
                .on_scroll(Msg::Wheel)
                .width(Size::Fixed(60.0))
                .height(Size::Fixed(30.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 100.0), &mut |_: &El<Msg>, _| (16.0, 16.0));
        // Its children sit in it, centered across it.
        let (group, icon) = (tree.nodes()[1].rect, tree.nodes()[2].rect);
        assert!(group.contains(icon.x, icon.y) && icon.y > group.y);
        // Clicks land on the group, not on what is in it.
        let (x, y) = (group.x + 20.0, group.y + 15.0);
        tree.input(&Input::PointerMove { x, y });
        let mut click = |button: u32| {
            tree.input(&Input::Press { button, x, y });
            tree.input(&Input::Release { button, x, y }).messages
        };
        assert_eq!(click(BTN_LEFT), vec![Msg::Click]);
        assert_eq!(click(BTN_MIDDLE), vec![Msg::Middle]);
        assert_eq!(click(BTN_RIGHT), vec![Msg::Menu]);
        // A notch up is a step up; fingers make a step of a few pixels.
        let notch = Scroll {
            steps_y: -1.0,
            ..Default::default()
        };
        assert_eq!(tree.input(&Input::Scroll(notch)).messages, vec![Msg::Wheel(1.0)]);
        let fingers = Scroll {
            source: ScrollSource::Finger,
            y: 20.0,
            ..Default::default()
        };
        assert!(tree.input(&Input::Scroll(fingers.clone())).messages.is_empty());
        assert_eq!(tree.input(&Input::Scroll(fingers)).messages, vec![Msg::Wheel(-1.0)]);
    }

    #[test]
    fn the_wheel_over_a_group_in_a_group_goes_to_the_one_that_hears_it() {
        use crate::input::Scroll;
        let mut tree = Tree::<i32>::default();
        let inner = El::press(0.0, vec![El::block(Ink::Primary, 2.0)], Some(1))
            .width(Size::Fixed(20.0))
            .height(Size::Fixed(20.0));
        tree.set(El::row(
            0.0,
            vec![
                El::press(0.0, vec![inner], Some(2))
                    .on_scroll(|steps| steps as i32 * 10)
                    .padding(Edges::all(10.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 100.0), &mut |_: &El<i32>, _| (0.0, 0.0));
        let inner = tree.nodes()[2].rect;
        tree.input(&Input::PointerMove {
            x: inner.x + 10.0,
            y: inner.y + 10.0,
        });
        let notch = Scroll {
            steps_y: 1.0,
            ..Default::default()
        };
        assert_eq!(tree.input(&Input::Scroll(notch)).messages, vec![-10]);
    }

    #[test]
    fn what_starts_waiting_asks_for_the_frames_it_pulses_in() {
        let press = |pending: bool| El::<()>::press(0.0, vec![El::icon("wifi")], Some(())).pending(pending);
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 100.0);
        tree.set(press(false));
        tree.layout_with(space, &mut measure);
        tree.update(1.0, 0.0, &Theme::default());
        assert_eq!(tree.wake(), None, "at rest");
        tree.set(press(true));
        tree.layout_with(space, &mut measure);
        assert_eq!(
            tree.wake(),
            Some(std::time::Duration::ZERO),
            "waiting, it asks for a frame"
        );
        assert!(tree.update(1.0 / 60.0, 0.0, &Theme::default()), "and pulses on");
    }

    #[test]
    fn a_gliding_block_moves_to_its_new_place_and_others_jump() {
        let column = |wide: f32| {
            El::<()>::row(
                0.0,
                vec![
                    El::block(Ink::Primary, 2.0)
                        .width(Size::Fixed(wide))
                        .height(Size::Fixed(10.0))
                        .glide(),
                    El::block(Ink::Primary, 2.0)
                        .width(Size::Fixed(wide))
                        .height(Size::Fixed(10.0)),
                ],
            )
        };
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 100.0);
        let width = |tree: &Tree<()>, at: usize| tree.state(tree.nodes()[at].id).unwrap().place[2].value;
        tree.set(column(10.0));
        tree.layout_with(space, &mut measure);
        assert_eq!(width(&tree, 1), 10.0, "placed at once the first time");
        tree.set(column(30.0));
        tree.layout_with(space, &mut measure);
        assert_eq!(width(&tree, 1), 10.0, "still where it was");
        assert_eq!(
            tree.wake(),
            Some(std::time::Duration::ZERO),
            "and it asks for a frame to move"
        );
        assert!(tree.update(1.0 / 60.0, 0.0, &Theme::default()));
        let between = width(&tree, 1);
        assert!(between > 10.0 && between < 30.0, "{between}");
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        assert_eq!(width(&tree, 1), 30.0);
        // The other never glides: it has no place of its own.
        assert!(!tree.state(tree.nodes()[2].id).unwrap().placed);
    }

    #[test]
    fn a_click_is_a_press_and_a_release_on_the_same_button() {
        use crate::el::ButtonStyle;
        let mut tree = Tree::<u8>::default();
        tree.set(El::row(
            8.0,
            vec![
                El::button("one", ButtonStyle::Filled, Some(1))
                    .width(Size::Fixed(50.0))
                    .height(Size::Fixed(20.0)),
                El::button("off", ButtonStyle::Filled, None)
                    .width(Size::Fixed(50.0))
                    .height(Size::Fixed(20.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 20.0), &mut |_: &El<u8>, _| (0.0, 0.0));
        let at = |x| Input::PointerMove { x, y: 10.0 };
        tree.input(&at(10.0));
        tree.input(&Input::Press {
            button: BTN_LEFT,
            x: 10.0,
            y: 10.0,
        });
        let done = tree.input(&Input::Release {
            button: BTN_LEFT,
            x: 10.0,
            y: 10.0,
        });
        assert_eq!(done.messages, vec![1]);
        // Pressed on it, released away: nothing.
        tree.input(&Input::Press {
            button: BTN_LEFT,
            x: 10.0,
            y: 10.0,
        });
        tree.input(&at(150.0));
        let done = tree.input(&Input::Release {
            button: BTN_LEFT,
            x: 150.0,
            y: 10.0,
        });
        assert!(done.messages.is_empty());
        // A disabled button takes no pointer at all.
        assert_eq!(tree.hit(80.0, 10.0), None);
    }

    fn key(keysym: Keysym, shift: bool) -> Input {
        Input::Key(crate::input::Key {
            keysym,
            code: 0,
            text: None,
            state: KeyState::Pressed,
            mods: crate::input::Mods {
                shift,
                ..Default::default()
            },
        })
    }

    #[test]
    fn tab_walks_the_buttons_round_and_enter_presses_the_focused_one() {
        use crate::el::ButtonStyle;
        let mut tree = Tree::<u8>::default();
        let button = |n: u8| {
            El::button("b", ButtonStyle::Tonal, Some(n))
                .width(Size::Fixed(40.0))
                .height(Size::Fixed(20.0))
        };
        tree.set(El::column(
            0.0,
            vec![El::row(4.0, vec![button(1), button(2)]), button(3)],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 100.0), &mut |_: &El<u8>, _| (0.0, 0.0));
        let press = |tree: &mut Tree<u8>, keysym, shift| tree.input(&key(keysym, shift));
        assert!(!tree.focus_visible);
        press(&mut tree, Keysym::Tab, false);
        assert!(tree.focus_visible);
        assert_eq!(press(&mut tree, Keysym::Return, false).messages, vec![1]);
        press(&mut tree, Keysym::Tab, false);
        press(&mut tree, Keysym::Tab, false);
        assert_eq!(press(&mut tree, Keysym::space, false).messages, vec![3]);
        // Round to the first, and back.
        press(&mut tree, Keysym::Tab, false);
        assert_eq!(press(&mut tree, Keysym::Return, false).messages, vec![1]);
        press(&mut tree, Keysym::ISO_Left_Tab, true);
        assert_eq!(press(&mut tree, Keysym::Return, false).messages, vec![3]);
        // Arrows stay among siblings and stop at the ends.
        press(&mut tree, Keysym::Tab, false);
        press(&mut tree, Keysym::Right, false);
        press(&mut tree, Keysym::Right, false);
        assert_eq!(press(&mut tree, Keysym::Return, false).messages, vec![2]);
        // A click hides the ring; Escape goes to the shell.
        tree.input(&Input::PointerMove { x: 5.0, y: 5.0 });
        tree.input(&Input::Press {
            button: BTN_LEFT,
            x: 5.0,
            y: 5.0,
        });
        assert!(!tree.focus_visible);
        assert!(press(&mut tree, Keysym::Escape, false).escaped);
    }

    #[test]
    fn a_slider_follows_a_drag_steps_by_wheel_and_keys() {
        let mut tree = Tree::<f32>::default();
        tree.set(El::row(
            0.0,
            vec![
                El::slider(20.0, 0.0, 100.0, 1.0, Some(|v| v))
                    .width(Size::Fixed(104.0))
                    .height(Size::Fixed(44.0)),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 44.0), &mut |_: &El<f32>, _| (0.0, 0.0));
        tree.input(&Input::PointerMove { x: 52.0, y: 20.0 });
        assert_eq!(
            tree.input(&Input::Press {
                button: BTN_LEFT,
                x: 52.0,
                y: 20.0
            })
            .messages,
            vec![50.0]
        );
        // Dragged on, past the end: the end.
        assert_eq!(
            tree.input(&Input::PointerMove { x: 300.0, y: 20.0 }).messages,
            vec![100.0]
        );
        tree.input(&Input::Release {
            button: BTN_LEFT,
            x: 300.0,
            y: 20.0,
        });
        // The wheel: up is more, a notch a step.
        tree.input(&Input::PointerMove { x: 50.0, y: 20.0 });
        let wheel = crate::input::Scroll {
            steps_y: -2.0,
            ..Default::default()
        };
        assert_eq!(tree.input(&Input::Scroll(wheel)).messages, vec![22.0]);
        // Keys on the focused slider move it, not the focus.
        tree.input(&key(Keysym::Tab, false));
        assert_eq!(tree.input(&key(Keysym::Right, false)).messages, vec![21.0]);
        assert_eq!(tree.input(&key(Keysym::End, false)).messages, vec![100.0]);
    }

    #[test]
    fn new_children_of_a_staggering_parent_come_in_one_after_another() {
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        let rows = |n: usize| El::column(0.0, (0..n).map(|at| El::text("x", Type::Body).key(at)).collect()).stagger();
        tree.set(rows(3));
        tree.layout_with(space, &mut measure);
        let waits: Vec<f32> = tree.nodes()[1..]
            .iter()
            .map(|node| tree.state(node.id).unwrap().wait)
            .collect();
        assert_eq!(waits, vec![0.0, STAGGER, 2.0 * STAGGER]);
        assert!(
            tree.nodes()[1..]
                .iter()
                .all(|node| tree.state(node.id).unwrap().appear.value == 0.0)
        );
        // One more: only it comes in; the others are there already.
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        tree.set(rows(4));
        tree.layout_with(space, &mut measure);
        let appeared: Vec<f32> = tree.nodes()[1..]
            .iter()
            .map(|node| tree.state(node.id).unwrap().appear.value)
            .collect();
        assert_eq!(appeared, vec![1.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn what_comes_in_asks_for_frames_and_without_motion_comes_at_once() {
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(El::column(0.0, (0..3).map(|at| El::text("x", Type::Body).key(at)).collect()).stagger());
        // Nothing moved before it came: still it wants a frame, at once.
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.wake(), Some(std::time::Duration::ZERO));
        // Without motion, all of it is there after the first frame.
        let mut off = Theme::default();
        off.motion.mode = crate::motion::Mode::Off;
        tree.update(1.0 / 60.0, 0.0, &off);
        assert_eq!(tree.wake(), None);
        assert!(
            tree.nodes()[1..]
                .iter()
                .all(|node| tree.state(node.id).unwrap().appear.value == 1.0)
        );
    }

    #[test]
    fn icons_pop_in_after_the_row_they_come_in_with_and_bounce_when_switched() {
        use crate::el::TileEl;
        let tile = |on: bool| {
            El::<()>::tile(TileEl {
                icon: "bell",
                title: "t".into(),
                subtitle: String::new(),
                on,
                pending: false,
                on_press: Some(()),
                on_more: None,
            })
        };
        let view =
            |on: bool| El::column(0.0, vec![El::text("title", Type::Body), El::row(0.0, vec![tile(on)])]).stagger();
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(view(false));
        tree.layout_with(space, &mut |_: &El<()>, _| (10.0, 10.0));
        // The tile, third in order, comes in with the row, the second child.
        let state = tree.state(tree.nodes()[3].id).unwrap();
        assert_eq!(state.pop.value, 0.35);
        assert_eq!(state.pop_wait, STAGGER + POP_AFTER);
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        assert_eq!(tree.state(tree.nodes()[3].id).unwrap().pop.value, 1.0);
        // Switched on: it bounces.
        tree.set(view(true));
        tree.layout_with(space, &mut |_: &El<()>, _| (10.0, 10.0));
        assert!(tree.state(tree.nodes()[3].id).unwrap().pop.value < 1.0);
    }

    #[test]
    fn rolling_text_remembers_what_it_said_and_rolls() {
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(El::column(0.0, vec![El::text("12:30", Type::Body).rolling()]));
        tree.layout_with(space, &mut measure);
        let id = tree.nodes()[1].id;
        assert_eq!(tree.state(id).unwrap().was, None);
        tree.set(El::column(0.0, vec![El::text("12:31", Type::Body).rolling()]));
        tree.layout_with(space, &mut measure);
        let state = tree.state(id).unwrap();
        assert_eq!(state.was.as_deref(), Some("12:30"));
        assert!(state.roll.is_moving());
    }

    #[test]
    fn what_roams_glides_to_another_parent_and_what_is_new_or_gone_fades() {
        let part = |name: &'static str| {
            El::<()>::block(Ink::Primary, 2.0)
                .width(Size::Fixed(20.0))
                .height(Size::Fixed(10.0))
                .glide()
                .roams()
                .key(name)
        };
        // Two places side by side, each with its parts.
        let bar = |start: Vec<&'static str>, end: Vec<&'static str>| {
            El::row(
                0.0,
                vec![
                    El::row(0.0, start.into_iter().map(part).collect())
                        .width(Size::Fill(1.0))
                        .key("start"),
                    El::row(0.0, end.into_iter().map(part).collect())
                        .width(Size::Fill(1.0))
                        .key("end"),
                ],
            )
        };
        let space = Rect::new(0.0, 0.0, 200.0, 20.0);
        let mut tree = Tree::<()>::default();
        tree.set(bar(vec!["clock", "tray"], vec![]));
        tree.layout_with(space, &mut measure);
        let id = |tree: &Tree<()>, key: &str| tree.node_of(key).unwrap().id;
        let clock = id(&tree, "clock");
        // At the first layout all is new: nothing comes in.
        assert_eq!(tree.state(clock).unwrap().appear.value, 1.0);
        // The clock to the other place: the same element, gliding there.
        tree.set(bar(vec!["tray"], vec!["clock"]));
        tree.layout_with(space, &mut measure);
        assert_eq!(id(&tree, "clock"), clock);
        assert_eq!(tree.wake(), Some(std::time::Duration::ZERO));
        tree.update(1.0 / 60.0, 0.0, &Theme::default());
        let at = tree.nodes().iter().position(|node| node.id == clock).unwrap();
        let shown = tree.shown_rects()[at].x;
        assert!(shown > 0.0 && shown < tree.nodes()[at].rect.x, "on its way: {shown}");
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        // A new one comes in; one taken off fades where it was.
        tree.set(bar(vec!["tray", "media"], vec![]));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.state(id(&tree, "media")).unwrap().appear.value, 0.0);
        assert_eq!(tree.leaving_count(), 1);
        assert_eq!(tree.wake(), Some(std::time::Duration::ZERO));
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        assert_eq!(tree.leaving_count(), 0, "faded away");
        assert_eq!(tree.state(id(&tree, "media")).unwrap().appear.value, 1.0);
        // All of it gone, as a page turned: nothing stays behind.
        tree.set(El::column(0.0, vec![El::text("another page", Type::Body).key("page")]));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.leaving_count(), 0);
    }

    #[test]
    fn a_button_stays_lit_with_the_pointer_on_a_button_in_it() {
        let mut tree = Tree::<u32>::default();
        let inner = El::press(
            0.0,
            vec![
                El::block(Ink::Primary, 2.0)
                    .width(Size::Fixed(20.0))
                    .height(Size::Fixed(20.0)),
            ],
            Some(2),
        )
        .key("window");
        tree.set(El::row(
            0.0,
            vec![
                El::press(0.0, vec![inner], Some(1))
                    .padding(Edges::all(10.0))
                    .key("workspace"),
            ],
        ));
        tree.layout_with(Rect::new(0.0, 0.0, 200.0, 100.0), &mut |_: &El<u32>, _| (20.0, 20.0));
        let lit = |tree: &Tree<u32>, key: &str| tree.state(tree.node_of(key).unwrap().id).unwrap().hover.target;
        // Beside the window, in the workspace: the workspace is lit.
        tree.input(&Input::PointerMove { x: 3.0, y: 33.0 });
        assert_eq!((lit(&tree, "workspace"), lit(&tree, "window")), (1.0, 0.0));
        // On the window: both.
        tree.input(&Input::PointerMove { x: 15.0, y: 45.0 });
        assert_eq!((lit(&tree, "workspace"), lit(&tree, "window")), (1.0, 1.0));
        // And a click there is the window's.
        tree.input(&Input::Press {
            button: BTN_LEFT,
            x: 15.0,
            y: 45.0,
        });
        assert_eq!(
            tree.input(&Input::Release {
                button: BTN_LEFT,
                x: 15.0,
                y: 45.0
            })
            .messages,
            vec![2]
        );
        // Off both, neither.
        tree.input(&Input::PointerLeave);
        assert_eq!((lit(&tree, "workspace"), lit(&tree, "window")), (0.0, 0.0));
    }

    #[test]
    fn what_layout_sets_moving_asks_for_the_next_frame() {
        let view = |time: &str, on: bool| {
            El::column(
                0.0,
                vec![El::text(time, Type::Body).rolling(), El::toggle(on, false, Some(()))],
            )
        };
        let mut tree = Tree::<()>::default();
        let space = Rect::new(0.0, 0.0, 300.0, 300.0);
        tree.set(view("12:30:00", false));
        tree.layout_with(space, &mut measure);
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        assert_eq!(tree.wake(), None, "at rest");
        // A frame steps its springs before it lays out: what starts rolling
        // there has a frame after, or it shows standing at its start.
        tree.set(view("12:30:01", false));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.wake(), Some(std::time::Duration::ZERO), "rolled");
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        tree.set(view("12:30:01", true));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.wake(), Some(std::time::Duration::ZERO), "switched");
        while tree.update(1.0 / 240.0, 0.0, &Theme::default()) {}
        tree.set(view("12:30:01", true));
        tree.layout_with(space, &mut measure);
        assert_eq!(tree.wake(), None, "the same again");
    }

    #[test]
    fn roles_name_what_elements_are() {
        let mut tree = Tree::<()>::default();
        tree.set(El::column(0.0, vec![El::text("x", Type::Body)]));
        tree.layout_with(Rect::new(0.0, 0.0, 100.0, 100.0), &mut measure);
        let roles: Vec<Role> = tree.nodes().iter().map(|node| node.role).collect();
        assert_eq!(roles, vec![Role::Group, Role::Text]);
    }
}
