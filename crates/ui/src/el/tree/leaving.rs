//! What glided and is gone from the description: shown where it last was,
//! fading out, while what was beside it closes up.

use std::collections::HashSet;

use super::{Id, ROOT, State, Tree, child_id, walk};
use crate::{
    app::Frame,
    el::{El, Kind, kinds},
    geometry::Rect,
    motion::{Part, Spring},
    text::Paragraph,
    theme::Theme,
};

/// An element gone, with all it held, as it last showed.
pub(super) struct Leaving<M> {
    id: Id,
    el: Option<El<M>>,
    rects: Vec<Rect>,
    states: Vec<Option<State>>,
    paragraphs: Vec<Vec<Paragraph>>,
    clip: Option<Rect>,
    fade: Spring,
}

/// Whether the node at `at` is held, however deep, by the one at `root`.
fn within<M>(all: &[(&El<M>, Id, Option<usize>)], mut at: usize, root: usize) -> bool {
    while let Some(parent) = all[at].2 {
        if parent == root {
            return true;
        }
        if parent < root {
            return false;
        }
        at = parent;
    }
    false
}

/// Whether the node at `at` is a list's row, or in one: rows fade their own way.
fn listed<M>(all: &[(&El<M>, Id, Option<usize>)], mut at: usize) -> bool {
    while let Some(parent) = all[at].2 {
        if matches!(all[parent].0.kind, Kind::List(_)) {
            return true;
        }
        at = parent;
    }
    false
}

/// Takes what `leaving` keeps out of `el`, the description going, its id `id`.
pub(super) fn detach<M>(el: &mut El<M>, id: Id, leaving: &mut [Leaving<M>]) {
    for (index, child) in el.children.iter_mut().enumerate() {
        let at = child_id(id, child, index);
        if let Some(gone) = leaving.iter_mut().find(|gone| gone.id == at) {
            gone.el = Some(std::mem::replace(child, El::spacer()));
        } else {
            detach(child, at, leaving);
        }
    }
}

impl<M: Clone> Tree<M> {
    /// Before `new` takes the description's place: each element that glides
    /// and is not in it, though what held it is, as it shows now. Where all
    /// around it goes too, as a page turned, nothing stays behind.
    pub(super) fn leaving_for(&self, new: &El<M>) -> Vec<Leaving<M>> {
        let Some(el) = self.el.as_ref().filter(|_| self.laid_out) else {
            return Vec::new();
        };
        let mut old = Vec::new();
        walk(el, ROOT, None, &mut old);
        if old.len() != self.nodes.len() {
            return Vec::new();
        }
        let mut now = Vec::new();
        walk(new, ROOT, None, &mut now);
        let there: HashSet<Id> = now.iter().map(|(_, id, _)| *id).collect();
        let shown = self.shown_rects();
        let mut found = Vec::new();
        let mut at = 0;
        while at < old.len() {
            let (el, id, parent) = old[at];
            let held = parent.is_some_and(|parent| there.contains(&old[parent].1));
            if !el.glide || there.contains(&id) || !held || listed(&old, at) {
                at += 1;
                continue;
            }
            let mut end = at + 1;
            while end < old.len() && within(&old, end, at) {
                end += 1;
            }
            let ids: Vec<Id> = old[at..end].iter().map(|(_, id, _)| *id).collect();
            let mut fade = Spring::new(1.0);
            fade.to(0.0);
            found.push(Leaving {
                id,
                el: None,
                rects: shown[at..end].to_vec(),
                states: ids.iter().map(|id| self.states.get(id).cloned()).collect(),
                paragraphs: ids
                    .iter()
                    .map(|id| self.paragraphs.get(id).cloned().unwrap_or_default())
                    .collect(),
                clip: self.nodes[at].clip,
                fade,
            });
            at = end;
        }
        found
    }

    /// Takes in what is leaving now, out of `old`, the description going.
    pub(super) fn keep_leaving(&mut self, old: &mut El<M>, mut leaving: Vec<Leaving<M>>) {
        if leaving.is_empty() {
            return;
        }
        detach(old, ROOT, &mut leaving);
        leaving.retain(|gone| gone.el.is_some());
        // It fades from the next frame: one is asked for.
        self.arrived |= !leaving.is_empty();
        self.leaving.extend(leaving);
    }

    /// Fades what is leaving `dt` seconds on; what is out of sight is let
    /// go. True while any still fades.
    pub(super) fn update_leaving(&mut self, dt: f32, theme: &Theme) -> bool {
        let feel = theme.motion.feel(Part::Content);
        let mut moving = false;
        for gone in &mut self.leaving {
            moving |= gone.fade.step(dt, &feel);
        }
        self.leaving
            .retain(|gone| gone.fade.is_moving() && gone.fade.value > 0.01);
        moving
    }

    /// What is leaving, where it last showed, as faint as it has faded.
    pub(super) fn paint_leaving(&self, frame: &mut Frame, theme: &Theme) {
        let outer = frame.current_clip();
        let base = frame.current_alpha();
        for gone in &self.leaving {
            let Some(el) = &gone.el else { continue };
            let mut all = Vec::new();
            walk(el, gone.id, None, &mut all);
            let clip = match (outer, gone.clip) {
                (Some(outer), Some(own)) => Some(outer.intersect(&own)),
                (outer, own) => outer.or(own),
            };
            frame.alpha(base * gone.fade.value.clamp(0.0, 1.0));
            frame.clip(clip);
            let looks = gone.rects.iter().zip(gone.states.iter().zip(&gone.paragraphs));
            for ((el, _, _), (rect, (state, laid))) in all.iter().zip(looks) {
                if let Some(state) = state {
                    kinds::paint(el, *rect, state, laid, false, frame, theme);
                    frame.clip(clip);
                }
            }
        }
        frame.alpha(base);
        frame.clip(outer);
    }

    /// How many elements are leaving now.
    pub fn leaving_count(&self) -> usize {
        self.leaving.len()
    }
}
