//! The clipboard watched and set from anywhere: every selection any program
//! makes told to the shell with the kinds it can be had as, read when asked
//! for, and replaced without the keyboard. Through the compositor's data
//! control: `ext-data-control-v1`, or the older
//! `wlr-data-control-unstable-v1` where that is all there is.

mod book;
pub mod pipe;
mod wire;

use std::rc::Rc;

use smithay_client_toolkit::reexports::client::{QueueHandle, globals::GlobalList};

pub use pipe::End;

use crate::{
    app::{App, Shell, Ui},
    clipboard::TEXT,
};
use book::{Book, Next};

/// The kind a password manager adds to what it copies; its content says
/// what for, `secret` for what is not to be kept.
pub const SECRET_HINT: &str = "x-kde-passwordManagerHint";

/// What is on the clipboard: a selection some program made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Which one: every selection gets the next number.
    pub id: u64,
    /// The kinds it can be had as, MIME types, in its owner's order.
    pub kinds: Vec<String>,
    /// Its owner marked it a secret, as a password manager does a password:
    /// not to be kept or shown.
    pub secret: bool,
    /// We put it there ourselves.
    pub own: bool,
}

impl Selection {
    pub fn has(&self, kind: &str) -> bool {
        self.kinds.iter().any(|offered| offered == kind)
    }

    /// The kind to read its text as, where it has text.
    pub fn text(&self) -> Option<&'static str> {
        TEXT.into_iter().find(|kind| self.has(kind))
    }
}

/// What the shell is told of a watched clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Another program put this on the clipboard.
    Selection(Selection),
    /// The clipboard is empty: its owner took back what it held, or is gone.
    Cleared,
    /// What was asked of a selection has come.
    Content(Content),
}

/// One kind of a selection, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// The selection it is of, by its `id`: by now, maybe not the last one.
    pub selection: u64,
    pub kind: String,
    /// What came of it; not all of it unless `end` is `End::Whole`.
    pub data: Vec<u8>,
    pub end: End,
}

/// What we put on the clipboard: the kinds it can be had as, each with its
/// bytes.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    kinds: Vec<(String, Rc<[u8]>)>,
}

impl Clip {
    /// `text`, under every name programs ask for text by.
    pub fn text(text: &str) -> Self {
        let bytes: Rc<[u8]> = text.as_bytes().into();
        Self {
            kinds: TEXT.iter().map(|kind| (kind.to_string(), bytes.clone())).collect(),
        }
    }

    /// And as `kind` too, as an image beside the text that names it. A kind
    /// it had already has these bytes instead.
    pub fn with(mut self, kind: &str, bytes: impl Into<Rc<[u8]>>) -> Self {
        self.kinds.retain(|(had, _)| had != kind);
        self.kinds.push((kind.to_owned(), bytes.into()));
        self
    }

    /// Marked a secret, as a password manager marks a password: programs
    /// that keep what is copied leave it out.
    pub fn secret(self) -> Self {
        self.with(SECRET_HINT, b"secret".as_slice())
    }

    pub fn kinds(&self) -> impl Iterator<Item = &str> {
        self.kinds.iter().map(|(kind, _)| kind.as_str())
    }

    /// Its bytes as `kind`, if it can be had so.
    pub fn bytes(&self, kind: &str) -> Option<Rc<[u8]>> {
        let (_, bytes) = self.kinds.iter().find(|(had, _)| had == kind)?;
        Some(bytes.clone())
    }
}

/// The compositor's data control, where it has one, and what came of it.
pub(crate) struct DataControl {
    manager: Option<wire::Manager>,
    /// The seat's clipboard: taken when the shell first asks to watch it.
    device: Option<wire::Device>,
    /// The shell asked to be told.
    watching: bool,
    book: Book<wire::Offer>,
}

impl DataControl {
    pub(crate) fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Self {
        Self {
            manager: wire::Manager::bind(globals, qh),
            device: None,
            watching: false,
            book: Book::default(),
        }
    }
}

impl<S: Shell> Ui<S> {
    /// From now on the shell is told of every selection any program makes,
    /// the one there already first: `Shell::clipboard`. False where the
    /// compositor lets no program watch the clipboard.
    pub fn watch_clipboard(&mut self) -> bool {
        self.data_control.watching = true;
        self.clipboard_device();
        self.data_control.manager.is_some()
    }

    /// What is on the clipboard now, once it is watched.
    pub fn selection(&self) -> Option<&Selection> {
        self.data_control.book.current()
    }

    /// Takes the seat's clipboard, if the shell wants it watched and there
    /// is a seat by now.
    pub(crate) fn clipboard_device(&mut self) {
        let control = &mut self.data_control;
        if !control.watching || control.device.is_some() {
            return;
        }
        let (Some(manager), Some(seat)) = (&control.manager, self.seat.seats().next()) else {
            return;
        };
        tracing::info!(protocol = manager.name(), "clipboard watched");
        control.device = Some(manager.device(&seat, &self.qh));
    }
}

/// What the compositor says of the clipboard, as `wire` hears it.
impl<S: Shell> App<S> {
    fn offer_introduced(&mut self, offer: wire::Offer) {
        self.ui.data_control.book.introduce(offer);
    }

    fn offer_kind(&mut self, offer: &wire::Offer, kind: String) {
        self.ui.data_control.book.kind(offer, kind);
    }

    /// An offer for the primary selection, which is not watched.
    fn offer_passed(&mut self, offer: wire::Offer) {
        self.ui.data_control.book.pass(&offer);
        offer.destroy();
    }

    fn offer_selected(&mut self, offer: Option<wire::Offer>) {
        let (before, next) = self.ui.data_control.book.select(offer);
        if let Some(before) = before {
            before.destroy();
        }
        tracing::debug!(?next, "selection");
        match next {
            Next::Nothing => {}
            Next::Tell(selection) => self.shell.clipboard(&mut self.ui, Event::Selection(selection)),
            Next::Cleared => self.shell.clipboard(&mut self.ui, Event::Cleared),
        }
    }

    /// The seat is gone, and its clipboard with it.
    fn device_finished(&mut self) {
        let control = &mut self.ui.data_control;
        if let Some(device) = control.device.take() {
            device.destroy();
        }
        for offer in control.book.clear() {
            offer.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Clip, SECRET_HINT, Selection};

    fn selection(kinds: &[&str]) -> Selection {
        Selection {
            id: 1,
            kinds: kinds.iter().map(|kind| kind.to_string()).collect(),
            secret: false,
            own: false,
        }
    }

    #[test]
    fn text_is_read_as_the_best_kind_offered() {
        let both = selection(&["text/html", "STRING", "text/plain", "text/plain;charset=utf-8"]);
        assert_eq!(both.text(), Some("text/plain;charset=utf-8"));
        assert_eq!(selection(&["STRING", "text/plain"]).text(), Some("text/plain"));
        assert_eq!(selection(&["image/png"]).text(), None);
        assert!(both.has("text/html") && !both.has("text"));
    }

    #[test]
    fn a_text_clip_goes_by_every_name_for_text() {
        let clip = Clip::text("hello");
        for kind in ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING"] {
            assert_eq!(clip.bytes(kind).as_deref(), Some(b"hello".as_slice()), "{kind}");
        }
        assert_eq!(clip.bytes("image/png"), None);
        assert_eq!(clip.kinds().count(), 4);
    }

    #[test]
    fn a_clip_takes_more_kinds_and_a_secret_mark() {
        let clip = Clip::text("hunter2").with("image/png", vec![1, 2, 3]).secret();
        assert_eq!(clip.bytes("image/png").as_deref(), Some([1, 2, 3].as_slice()));
        assert_eq!(clip.bytes(SECRET_HINT).as_deref(), Some(b"secret".as_slice()));
        // A kind given again is replaced, not offered twice.
        let clip = clip.with("image/png", vec![9]);
        assert_eq!(clip.bytes("image/png").as_deref(), Some([9].as_slice()));
        assert_eq!(clip.kinds().filter(|kind| *kind == "image/png").count(), 1);
    }
}
