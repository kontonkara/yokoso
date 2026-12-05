//! What waits for an activation token: something the launcher starts, a
//! tray item's answer to a click, a notification's action. A token is
//! asked for on the surface the input came to, and what waited goes on as
//! it comes, or without one where the compositor gives none: the window
//! that shows for it takes the focus, an application already running
//! brought to the front as well as one just started.

use yokoso_ui::app::Ui;

use super::{Bar, Message, Place, launcher};
use crate::{notify, sni};

/// What goes on once the token is there.
#[derive(Debug, PartialEq)]
pub enum Waits {
    /// What the launcher starts: the token goes into its environment.
    Start(Box<launcher::Start>),
    /// Something asked of a tray item: the token is given to it first.
    Tray(sni::Ask),
    /// A notification's action: its app is told the token, then the
    /// action; then that the notification is closed, where the action
    /// closes it.
    Invoke { id: u32, key: String, closes: bool },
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
            Waits::Tray(ask) => {
                if let (Some(token), Some(address)) = (token, ask.address()) {
                    self.ask_tray(sni::Ask::Token(address.to_owned(), token));
                }
                self.ask_tray(ask);
            }
            Waits::Invoke { id, key, closes } => {
                self.tell(notify::Ask::Invoke(id, key, token));
                if closes {
                    self.tell(notify::Ask::Closed(id, notify::Reason::Dismissed));
                }
            }
        }
    }
}
