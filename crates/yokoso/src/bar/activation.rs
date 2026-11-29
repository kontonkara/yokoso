//! What waits for an activation token: something the launcher starts. A
//! token is asked for on the surface the input came to, and what waited
//! goes on as it comes, or without one where the compositor gives none:
//! the window that shows for it takes the focus, an application already
//! running brought to the front as well as one just started.

use yokoso_ui::app::Ui;

use super::{Bar, Message, Place, launcher};

/// What goes on once the token is there.
#[derive(Debug, PartialEq)]
pub enum Waits {
    /// What the launcher starts: the token goes into its environment.
    Start(Box<launcher::Start>),
}

impl Bar {
    /// `waits` goes on with a token for the input just now on `place`.
    pub(super) fn with_token(&mut self, ui: &mut Ui<Self>, place: Place, waits: Waits) {
        ui.activation_token(place, move |token| Message::Token(waits, token));
    }

    /// The token is there, or there is none to be had: what waited goes on.
    pub(super) fn go_on(&mut self, waits: Waits, token: Option<String>) {
        match waits {
            Waits::Start(start) => self.launcher.start(&start, token.as_deref()),
        }
    }
}
