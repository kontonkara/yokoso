//! Which of the offers the compositor has introduced is the selection now,
//! and what there is to tell of it: kept apart from the wire, to be tried
//! without one.

use super::{SECRET_HINT, Selection};

/// What a change of the selection asks for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// Nothing to tell.
    Nothing,
    /// A new selection, to tell of.
    Tell(Selection),
    /// The clipboard is empty now, to tell of.
    Cleared,
}

/// The offers introduced, and the one that is the selection. `O` is an
/// offer on the wire.
pub(super) struct Book<O> {
    /// Introduced, and not yet said what for; their kinds come first.
    introduced: Vec<(O, Vec<String>)>,
    /// The selection's offer and what it is, while there is one.
    current: Option<(O, Selection)>,
    /// How many selections there have been: the last one's number.
    count: u64,
}

impl<O> Default for Book<O> {
    fn default() -> Self {
        Self {
            introduced: Vec::new(),
            current: None,
            count: 0,
        }
    }
}

impl<O: PartialEq> Book<O> {
    /// A new offer: its kinds follow, then what it is for.
    pub fn introduce(&mut self, offer: O) {
        self.introduced.push((offer, Vec::new()));
    }

    /// One more kind `offer` can be had as.
    pub fn kind(&mut self, offer: &O, kind: String) {
        if let Some((_, kinds)) = self.introduced.iter_mut().find(|(known, _)| known == offer) {
            kinds.push(kind);
        }
    }

    /// `offer` was for something we do not watch: it is the caller's to
    /// destroy.
    pub fn pass(&mut self, offer: &O) {
        self.introduced.retain(|(known, _)| known != offer);
    }

    /// `offer` is the selection now, or nothing is. Gives back the offer
    /// that was, to be destroyed, and what there is to tell. `own`, the kinds
    /// of what we just put there ourselves: a selection of those is ours,
    /// and not told.
    pub fn select(&mut self, offer: Option<O>, own: Option<&[String]>) -> (Option<O>, Next) {
        let before = self.current.take().map(|(offer, _)| offer);
        let Some(offer) = offer else {
            let next = if before.is_some() { Next::Cleared } else { Next::Nothing };
            return (before, next);
        };
        let kinds = match self.introduced.iter().position(|(known, _)| *known == offer) {
            Some(at) => self.introduced.remove(at).1,
            None => Vec::new(),
        };
        self.count += 1;
        let selection = Selection {
            id: self.count,
            // Until its hint is read, what carries one is taken for a secret.
            secret: kinds.iter().any(|kind| kind == SECRET_HINT),
            own: own.is_some_and(|own| *own == *kinds),
            kinds,
        };
        self.current = Some((offer, selection.clone()));
        let next = if selection.own {
            Next::Nothing
        } else {
            Next::Tell(selection)
        };
        (before, next)
    }

    /// The selection's offer and what it is, while there is one.
    pub fn offer(&self) -> Option<(&O, &Selection)> {
        self.current.as_ref().map(|(offer, selection)| (offer, selection))
    }

    /// The selection, while there is one.
    pub fn current(&self) -> Option<&Selection> {
        self.current.as_ref().map(|(_, selection)| selection)
    }

    /// Forgets everything, as when the seat is gone: every offer held is
    /// given back, to be destroyed.
    pub fn clear(&mut self) -> Vec<O> {
        let introduced = std::mem::take(&mut self.introduced).into_iter().map(|(offer, _)| offer);
        introduced.chain(self.current.take().map(|(offer, _)| offer)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Book, Next};
    use crate::data_control::SECRET_HINT;

    /// A book with `offer` introduced, of these kinds.
    fn offered(book: &mut Book<u32>, offer: u32, kinds: &[&str]) {
        book.introduce(offer);
        for kind in kinds {
            book.kind(&offer, kind.to_string());
        }
    }

    fn told(next: Next) -> super::Selection {
        match next {
            Next::Tell(selection) => selection,
            other => panic!("nothing told: {other:?}"),
        }
    }

    #[test]
    fn a_selection_is_told_with_its_kinds_in_order() {
        let mut book = Book::default();
        offered(&mut book, 7, &["text/html", "text/plain"]);
        let (before, next) = book.select(Some(7), None);
        assert_eq!(before, None);
        let selection = told(next);
        assert_eq!(selection.kinds, ["text/html", "text/plain"]);
        assert_eq!((selection.id, selection.secret, selection.own), (1, false, false));
        assert_eq!(book.current(), Some(&selection));
    }

    #[test]
    fn the_next_one_gives_the_old_offer_back_and_counts_on() {
        let mut book = Book::default();
        offered(&mut book, 7, &["text/plain"]);
        book.select(Some(7), None);
        offered(&mut book, 8, &["image/png"]);
        let (before, next) = book.select(Some(8), None);
        assert_eq!(before, Some(7));
        let selection = told(next);
        assert_eq!(
            (selection.id, selection.kinds.as_slice()),
            (2, ["image/png".to_owned()].as_slice())
        );
    }

    #[test]
    fn an_emptied_clipboard_is_told_once() {
        let mut book = Book::default();
        // Empty from the start: nothing happened.
        assert_eq!(book.select(None, None), (None, Next::Nothing));
        offered(&mut book, 7, &["text/plain"]);
        book.select(Some(7), None);
        assert_eq!(book.select(None, None), (Some(7), Next::Cleared));
        assert_eq!(book.current(), None);
        assert_eq!(book.select(None, None), (None, Next::Nothing));
    }

    #[test]
    fn our_own_is_kept_but_not_told() {
        let mut book = Book::default();
        let ours = ["text/plain".to_owned(), "STRING".to_owned()];
        offered(&mut book, 7, &["text/plain", "STRING"]);
        assert_eq!(book.select(Some(7), Some(&ours)), (None, Next::Nothing));
        assert!(book.current().is_some_and(|selection| selection.own));
        // Another program's, while ours was awaited: told, as its kinds differ.
        offered(&mut book, 8, &["text/plain"]);
        assert!(!told(book.select(Some(8), Some(&ours)).1).own);
    }

    #[test]
    fn what_carries_the_hint_is_taken_for_a_secret() {
        let mut book = Book::default();
        offered(&mut book, 7, &["text/plain", SECRET_HINT]);
        assert!(told(book.select(Some(7), None).1).secret);
    }

    #[test]
    fn an_offer_for_something_else_leaves_the_selection_be() {
        let mut book = Book::default();
        offered(&mut book, 7, &["text/plain"]);
        book.select(Some(7), None);
        offered(&mut book, 8, &["text/plain"]);
        book.pass(&8);
        assert_eq!(book.current().map(|selection| selection.id), Some(1));
        // Passed over, it is not the book's to give back.
        assert_eq!(book.clear(), [7]);
    }

    #[test]
    fn kinds_go_to_the_offer_they_are_of() {
        let mut book = Book::default();
        book.introduce(7);
        book.introduce(8);
        book.kind(&8, "image/png".into());
        book.kind(&7, "text/plain".into());
        book.kind(&9, "nobody/knows".into());
        assert_eq!(told(book.select(Some(8), None).1).kinds, ["image/png"]);
        // An offer never introduced is still a selection, of no kinds.
        assert_eq!(told(book.select(Some(9), None).1).kinds, Vec::<String>::new());
    }

    #[test]
    fn clearing_gives_every_offer_back() {
        let mut book = Book::default();
        offered(&mut book, 7, &["text/plain"]);
        book.select(Some(7), None);
        offered(&mut book, 8, &["text/plain"]);
        assert_eq!(book.clear(), [8, 7]);
        assert_eq!(book.current(), None);
        assert_eq!(book.clear(), Vec::<u32>::new());
    }
}
