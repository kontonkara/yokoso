//! Toasts: notifications as they come, in a column at the top right, the
//! newest on top. Each comes in from the right, the others make room for it
//! on a spring; it goes back out to the right, fading, and the others close
//! the gap. Each has its content laid out on its own, as tall as it needs.

use yokoso_ui::{
    Rect,
    app::{Frame, View},
    el::{Align, Edges, El, Ink, Size, Type, tree::Tree},
    motion::{Part, Spring},
    text::Text,
    theme::Theme,
};

use super::Msg;
use crate::notify::{Notification, Urgency};

/// A toast's width; the room around for its shadow; between two.
pub const WIDTH: f32 = 344.0;
pub const PAD: f32 = 10.0;
const GAP: f32 = 8.0;
/// The strip they show in: as wide as a toast and its shadow.
pub const STRIP: f32 = WIDTH + 2.0 * PAD;

pub struct Toast {
    pub id: u32,
    pub tree: Tree<Msg>,
    /// Its top, and how far in it has come: 0 out at the right, 1 in place.
    y: Spring,
    slide: Spring,
    pub height: f32,
    pub leaving: bool,
    pub critical: bool,
    /// Its content to be built anew: new, or replaced.
    pub stale: bool,
    placed: bool,
    /// Its place in the order they came in.
    came: u64,
}

impl Toast {
    fn rect(&self, left: bool) -> Rect {
        let travel = (1.0 - self.slide.value.clamp(0.0, 1.0)) * (WIDTH + PAD);
        let x = if left { PAD - travel } else { PAD + travel };
        Rect::new(x, self.y.value, WIDTH, self.height)
    }

    /// Gone out at the right, and still.
    fn out(&self) -> bool {
        self.leaving && self.slide.value <= 0.02 && !self.slide.is_moving()
    }
}

#[derive(Default)]
pub struct Toasts {
    /// Newest first, but for those that came while one was pinned.
    pub list: Vec<Toast>,
    /// What waits for room, oldest first.
    pub waiting: Vec<u32>,
    /// The toast under the pointer, its input to it.
    pub hovered: Option<u32>,
    /// The toast the pointer is on, or was on a moment ago: it stays where
    /// it is, those that come meanwhile coming in below it.
    pub pinned: Option<u32>,
    /// Screen corner orientation set from `notifications.position`.
    pub left: bool,
    pub bottom: bool,
    /// Previous surface height, used to keep bottom-anchored toasts stationary across resizes.
    last_view_h: f32,
    /// How many came so far: their order.
    came: u64,
}

impl Toasts {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.waiting.is_empty()
    }

    /// Shown, of those not on their way out.
    fn showing(&self) -> usize {
        self.list.iter().filter(|toast| !toast.leaving).count()
    }

    /// One more, or one anew in its place; waits while `most` show. A new
    /// one goes on top, or just below the pinned one.
    pub fn show(&mut self, id: u32, critical: bool, most: usize) {
        if let Some(toast) = self.list.iter_mut().find(|toast| toast.id == id && !toast.leaving) {
            toast.stale = true;
            toast.critical = critical;
            return;
        }
        if self.waiting.contains(&id) {
            return;
        }
        if self.showing() >= most.max(1) {
            self.waiting.push(id);
            return;
        }
        let at = self
            .pinned
            .and_then(|pinned| self.list.iter().position(|toast| toast.id == pinned && !toast.leaving))
            .map_or(0, |pinned| pinned + 1);
        self.came += 1;
        self.list.insert(
            at,
            Toast {
                id,
                tree: Tree::default(),
                y: Spring::pixels(PAD),
                slide: Spring::new(0.0),
                height: 0.0,
                leaving: false,
                critical,
                stale: true,
                placed: false,
                came: self.came,
            },
        );
    }

    /// Out it goes, or out of the queue.
    pub fn leave(&mut self, id: u32) {
        self.waiting.retain(|other| *other != id);
        if let Some(toast) = self.list.iter_mut().find(|toast| toast.id == id && !toast.leaving) {
            toast.leaving = true;
            toast.slide.to(0.0);
        }
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        if self.pinned == Some(id) {
            self.unpin();
        }
    }

    /// None pinned: the newest on top again.
    pub fn unpin(&mut self) {
        self.pinned = None;
        self.list.sort_by_key(|toast| std::cmp::Reverse(toast.came));
    }

    /// The next waiting one, where there is room for it.
    pub fn next(&mut self, most: usize) -> Option<u32> {
        let room = self.showing() < most.max(1);
        (room && !self.waiting.is_empty()).then(|| self.waiting.remove(0))
    }

    /// Shown, or waiting its turn.
    pub fn knows(&self, id: u32) -> bool {
        self.has(id) || self.waiting.contains(&id)
    }

    pub fn has(&self, id: u32) -> bool {
        self.list.iter().any(|toast| toast.id == id && !toast.leaving)
    }

    pub fn any_critical(&self) -> bool {
        self.list.iter().any(|toast| toast.critical)
    }

    /// Total logical height needed for the current toast stack plus padding
    /// and shadow room, so the layer surface stays tightly sized for blur.
    pub fn stack_height(&self) -> f32 {
        let mut count = 0usize;
        let mut total = 0.0f32;
        for toast in &self.list {
            if toast.height > 0.0 {
                total += toast.height;
                count += 1;
            }
        }
        if count == 0 {
            return 180.0;
        }
        total + GAP * (count.saturating_sub(1) as f32) + 2.0 * PAD + 24.0
    }

    /// Moves them `dt` seconds on; those gone out are let go. True while
    /// one moves.
    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        let place = theme.motion.feel(Part::Micro);
        let slide = theme.motion.feel(Part::Content);
        let mut moving = false;
        for toast in &mut self.list {
            moving |= toast.y.step(dt, &place);
            moving |= toast.slide.step(dt, &slide);
            moving |= toast.tree.update(dt, now, theme);
        }
        self.list.retain(|toast| !toast.out());
        if self.list.is_empty() {
            self.last_view_h = 0.0;
        }
        moving
    }

    pub fn wake(&self) -> Option<std::time::Duration> {
        self.list.iter().filter_map(|toast| toast.tree.wake()).min()
    }

    /// Lays each out, `content` giving what a stale one shows, and sets
    /// where each goes: one under another from the top, the newest first;
    /// one leaving stays where it is, and so does the pinned one.
    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme, content: impl Fn(u32) -> Option<El<Msg>>) {
        let inside = View {
            width: WIDTH,
            height: view.height,
            scale: view.scale,
        };
        for toast in &mut self.list {
            if toast.stale
                && let Some(el) = content(toast.id)
            {
                // Under a column: the toast as tall as it needs, not the room.
                toast.tree.set(El::column(0.0, vec![el]));
                toast.stale = false;
            }
            if toast.tree.needs_layout(&inside) {
                toast.tree.layout(&inside, text, theme);
            }
            toast.height = toast.tree.nodes().get(1).map_or(0.0, |toast| toast.rect.h);
        }
        if self.bottom {
            // The layer surface is anchored to the bottom edge, so resizing it
            // shifts local y=0 by the height delta. Offset placed toasts by the
            // same delta so they stay fixed on screen across stack resizes.
            if self.last_view_h > 0.0 {
                let delta = view.height - self.last_view_h;
                if delta.abs() > 0.5 {
                    for toast in &mut self.list {
                        if toast.placed {
                            toast.y.value += delta;
                            toast.y.target += delta;
                        }
                    }
                }
            }
            self.last_view_h = view.height;
            let mut y = view.height - PAD;
            for toast in &mut self.list {
                if toast.leaving {
                    continue;
                }
                if self.pinned == Some(toast.id) && toast.placed {
                    y = toast.y.target - GAP;
                    continue;
                }
                let top = (y - toast.height).max(PAD);
                if toast.placed {
                    toast.y.to(top);
                } else {
                    toast.y.snap(top);
                    toast.slide.to(1.0);
                    toast.placed = true;
                }
                y = top - GAP;
            }
        } else {
            self.last_view_h = 0.0;
            let mut y = PAD;
            for toast in &mut self.list {
                if toast.leaving {
                    continue;
                }
                if self.pinned == Some(toast.id) && toast.placed {
                    // Where it is, those below it from there.
                    y = toast.y.target + toast.height + GAP;
                    continue;
                }
                if toast.placed {
                    toast.y.to(y);
                } else {
                    // New: in place at once, coming in from the edge.
                    toast.y.snap(y);
                    toast.slide.to(1.0);
                    toast.placed = true;
                }
                y += toast.height + GAP;
            }
        }
    }

    pub fn render(&self, frame: &mut Frame, theme: &Theme, opacity: f32) {
        let colors = &theme.colors;
        let radius = theme.sizes.radius;
        let base = frame.offset();
        for toast in self.list.iter().rev() {
            let shown = toast.slide.value.clamp(0.0, 1.0);
            if shown <= 0.0 {
                continue;
            }
            let rect = toast.rect(self.left);
            frame.alpha(shown);
            frame.shadow(rect, radius, 12.0, colors.shadow.alpha(0.35));
            frame.fill(rect, radius, colors.surface_container_high.alpha(opacity));
            if toast.critical {
                frame.ring(rect, radius, 1.5, colors.error);
            }
            frame.clip(Some(rect));
            frame.set_offset(base.0 + rect.x, base.1 + rect.y);
            toast.tree.paint(frame, theme);
            frame.set_offset(base.0, base.1);
            frame.clip(None);
        }
        frame.alpha(1.0);
    }

    /// Where they take the pointer: each where it is now.
    pub fn rects(&self) -> Vec<Rect> {
        self.list
            .iter()
            .filter(|toast| !toast.leaving)
            .map(|toast| toast.rect(self.left))
            .collect()
    }

    /// Where the action `key` of the toast `id` is in the column: in its
    /// place, for a test to press it. None where that toast or action is not
    /// there now.
    pub fn action_rect(&self, id: u32, key: &str) -> Option<Rect> {
        let toast = self.list.iter().find(|toast| toast.id == id && !toast.leaving)?;
        let at = toast.tree.rect_of(("action", id, key))?;
        let rect = toast.rect(self.left);
        Some(Rect::new(rect.x + at.x, rect.y + at.y, at.w, at.h))
    }

    /// The toast at `x`, `y`, and where in it that is.
    pub fn at(&self, x: f32, y: f32) -> Option<(u32, f32, f32)> {
        self.list
            .iter()
            .filter(|toast| !toast.leaving)
            .map(|toast| (toast.id, toast.rect(self.left)))
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(id, rect)| (id, x - rect.x, y - rect.y))
    }

    pub fn tree_mut(&mut self, id: u32) -> Option<&mut Tree<Msg>> {
        self.list
            .iter_mut()
            .find(|toast| toast.id == id && !toast.leaving)
            .map(|toast| &mut toast.tree)
    }

    pub fn moving(&self) -> bool {
        self.list
            .iter()
            .any(|toast| toast.y.is_moving() || toast.slide.is_moving())
    }
}

/// The body as lines of plain text, bold, and links.
fn body_spans(notification: &Notification) -> El<Msg> {
    let id = notification.id;
    let mut lines: Vec<Vec<El<Msg>>> = vec![Vec::new()];
    for span in &notification.spans {
        let pieces: Vec<&str> = match span {
            crate::notify::Span::Text(text) | crate::notify::Span::Bold(text) => text.split('\n').collect(),
            crate::notify::Span::Link { label, .. } => vec![label.as_str()],
        };
        for (at, piece) in pieces.into_iter().enumerate() {
            if at > 0 {
                lines.push(Vec::new());
            }
            if piece.is_empty() {
                continue;
            }
            let el = match span {
                crate::notify::Span::Bold(_) => El::text(piece, Type::Body).weight(700.0).ink(Ink::OnSurface),
                crate::notify::Span::Link { url, .. } => El::press(
                    0.0,
                    vec![El::text(piece, Type::Body).ink(Ink::Primary)],
                    Some(Msg::OpenUrl(url.clone())),
                )
                .key(("body-link", id, url.as_str())),
                crate::notify::Span::Text(_) => El::text(piece, Type::Body).ink(Ink::OnSurfaceVariant),
            };
            lines.last_mut().unwrap().push(el);
        }
    }
    El::column(
        2.0,
        lines
            .into_iter()
            .filter(|line| !line.is_empty())
            .map(|line| El::row(4.0, line).width(Size::Fill(1.0)))
            .collect(),
    )
    .width(Size::Fill(1.0))
}

/// A toast's content: the app with its icon and a close button; the summary
/// and the body, a picture of its own beside them; its buttons; a field for a
/// reply where the app takes one, `draft` in it.
pub fn view(notification: &Notification, draft: &str, theme: &Theme) -> El<Msg> {
    let id = notification.id;
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.6));
    let icon = match &notification.icon {
        Some(picture) => El::picture(picture.clone())
            .width(Size::Fixed(16.0))
            .height(Size::Fixed(16.0)),
        None => El::icon("bell")
            .ink(faint)
            .width(Size::Fixed(16.0))
            .height(Size::Fixed(16.0)),
    };
    let app = if notification.app.is_empty() {
        "Notification".to_owned()
    } else {
        notification.app.clone()
    };
    let mut head_items = vec![
        icon,
        El::text(app, Type::Label).ink(faint).ellipsis().width(Size::Fill(1.0)),
    ];
    if !notification.app.is_empty() {
        head_items.push(
            El::press(
                0.0,
                vec![El::icon("bell-off").ink(faint)],
                Some(Msg::ToastQuiet(id, notification.app.clone())),
            )
            .key(("mute", id))
            .padding(Edges::all(2.0))
            .tooltip("Mute app for 1h"),
        );
    }
    let head = El::row(8.0, head_items).align(Align::Center).width(Size::Fill(1.0));
    let summary_ink = if notification.urgency == Urgency::Critical {
        Ink::Error
    } else {
        Ink::OnSurface
    };
    let mut words = vec![
        El::text(notification.summary.clone(), Type::Title)
            .weight(600.0)
            .ink(summary_ink)
            .width(Size::Fill(1.0)),
    ];
    if !notification.spans.is_empty() {
        words.push(body_spans(notification));
    } else if !notification.body.is_empty() {
        words.push(
            El::text(notification.body.clone(), Type::Body)
                .ink(Ink::OnSurfaceVariant)
                .width(Size::Fill(1.0)),
        );
    }
    if let Some(value) = notification.progress {
        let done = f32::from(value);
        words.push(
            El::row(
                0.0,
                vec![
                    El::block(Ink::Primary, 2.0)
                        .width(Size::Fill(done.max(0.01)))
                        .height(Size::Fixed(4.0)),
                    El::block(faint, 2.0)
                        .width(Size::Fill((100.0 - done).max(0.01)))
                        .height(Size::Fixed(4.0)),
                ],
            )
            .width(Size::Fill(1.0))
            .height(Size::Fixed(4.0))
            .key(("progress", id)),
        );
    }
    let mut middle = vec![El::column(3.0, words).width(Size::Fill(1.0))];
    if let Some(image) = &notification.image {
        middle.push(
            El::picture(image.clone())
                .width(Size::Fixed(42.0))
                .height(Size::Fixed(42.0)),
        );
    }
    let mut rows = vec![head, El::row(12.0, middle).align(Align::Center).width(Size::Fill(1.0))];
    let is_mark_read = |key: &str, label: &str| {
        let kl = key.to_ascii_lowercase();
        let ll = label.to_ascii_lowercase();
        kl.contains("read") || kl.contains("mark") || ll.contains("read")
    };
    let visible_actions: Vec<&(String, String)> = notification
        .actions
        .iter()
        .filter(|(k, l)| !is_mark_read(k, l))
        .collect();
    if !visible_actions.is_empty() {
        rows.push(El::row(
            6.0,
            visible_actions
                .into_iter()
                .map(|(key, label)| {
                    El::press(
                        0.0,
                        vec![El::text(label.clone(), Type::Label).ink(Ink::OnSurface)],
                        Some(Msg::ToastAction(id, key.clone())),
                    )
                    .pill()
                    .selected(true)
                    .padding(Edges::xy(10.0, 5.0))
                    .key(("action", id, key.as_str()))
                })
                .collect(),
        ));
    }
    let inline: Vec<&str> = notification
        .spans
        .iter()
        .filter_map(|span| match span {
            crate::notify::Span::Link { url, .. } => Some(url.as_str()),
            _ => None,
        })
        .collect();
    let chips: Vec<&String> = notification
        .links
        .iter()
        .filter(|url| !inline.contains(&url.as_str()))
        .collect();
    if !chips.is_empty() {
        rows.push(El::row(
            6.0,
            chips
                .into_iter()
                .enumerate()
                .map(|(idx, url)| {
                    El::press(
                        5.0,
                        vec![
                            El::icon("external-link").ink(Ink::Primary),
                            El::text(crate::notify::link_label(url), Type::Label)
                                .ink(Ink::Primary)
                                .ellipsis(),
                        ],
                        Some(Msg::OpenUrl(url.clone())),
                    )
                    .pill()
                    .selected(true)
                    .padding(Edges::xy(10.0, 5.0))
                    .tooltip(url.clone())
                    .key(("link", id, idx))
                })
                .collect(),
        ));
    }
    if let Some(placeholder) = &notification.reply {
        rows.push(
            El::field(draft, placeholder.clone(), Some(move |text| Msg::ToastDraft(id, text)))
                .on_submit(Msg::ToastReply(id))
                .key(("reply", id))
                .width(Size::Fill(1.0)),
        );
    }
    let middle_action = notification
        .actions
        .iter()
        .find(|(k, l)| is_mark_read(k, l))
        .or_else(|| notification.actions.first())
        .map(|(k, _)| Msg::ToastAction(id, k.clone()));
    let mut toast = El::press(
        0.0,
        vec![El::column(7.0, rows).width(Size::Fill(1.0))],
        notification.default_action.then_some(Msg::ToastOpen(id)),
    )
    .on_secondary(Msg::ToastClose(id));
    if let Some(action) = middle_action {
        toast = toast.on_middle(action);
    }
    toast
        .key(("toast", id))
        .padding(Edges::xy(14.0, 12.0))
        .width(Size::Fixed(WIDTH))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(toasts: &Toasts) -> Vec<u32> {
        toasts
            .list
            .iter()
            .filter(|toast| !toast.leaving)
            .map(|toast| toast.id)
            .collect()
    }

    #[test]
    fn the_pinned_one_stays_and_the_others_come_and_go_below_it() {
        let mut toasts = Toasts::default();
        for id in 1..=5 {
            toasts.show(id, false, 3);
        }
        assert_eq!(ids(&toasts), [3, 2, 1], "the newest on top");
        assert_eq!(toasts.waiting, [4, 5]);
        // The pointer on the top one: the others go, the waiting ones come
        // in below it, nothing above it to push it down.
        toasts.pinned = Some(3);
        toasts.leave(1);
        toasts.leave(2);
        while let Some(next) = toasts.next(3) {
            toasts.show(next, false, 3);
        }
        assert_eq!(ids(&toasts), [3, 5, 4]);
        // Closed while it waited: gone from the queue.
        toasts.show(6, false, 3);
        toasts.leave(6);
        assert!(toasts.waiting.is_empty());
        // Let go: the newest on top again.
        toasts.unpin();
        assert_eq!(ids(&toasts), [5, 4, 3]);
        // Closed while pinned: let go as well.
        toasts.pinned = Some(4);
        toasts.leave(4);
        assert_eq!(toasts.pinned, None);
    }
}
