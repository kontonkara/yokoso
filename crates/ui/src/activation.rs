//! Activation tokens (`xdg_activation_v1`): what lets a window take the
//! focus when the shell is why it shows, as one an application opens once
//! started from the launcher. The shell asks for one on the surface an
//! input came to, by that input's serial; the compositor answers a moment
//! later, and the answer goes to the shell as a message of its own. Where
//! the compositor has no such protocol, or says nothing in time, the answer
//! is none, and what waited for it goes on without.

use std::time::Duration;

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        client::{Connection, Proxy, QueueHandle, globals::GlobalList},
        protocols::xdg::activation::v1::client::{
            xdg_activation_token_v1::{self, XdgActivationTokenV1},
            xdg_activation_v1::XdgActivationV1,
        },
    },
};

use crate::{
    app::{App, Shell, Ui},
    scale::Silent,
};

/// How long an answer is waited for: what a token is for goes on without
/// one sooner than anyone would notice the wait.
const WAIT: Duration = Duration::from_millis(100);

/// What an answer is made into: the shell's message.
type Then<M> = Box<dyn FnOnce(Option<String>) -> M>;

/// Those waiting for an answer, each by the number of its asking.
struct Waiting<M> {
    next: u32,
    list: Vec<(u32, Then<M>)>,
}

impl<M> Default for Waiting<M> {
    fn default() -> Self {
        Self {
            next: 0,
            list: Vec::new(),
        }
    }
}

impl<M> Waiting<M> {
    fn add(&mut self, then: Then<M>) -> u32 {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        self.list.push((id, then));
        id
    }

    /// The one that asked as `id`, if it waits still: answered once, by
    /// the compositor or by the time running out, whichever is first.
    fn take(&mut self, id: u32) -> Option<Then<M>> {
        let at = self.list.iter().position(|(known, _)| *known == id)?;
        Some(self.list.remove(at).1)
    }
}

/// The compositor's global, where it has one, and who waits for a token.
pub struct Activation<M> {
    manager: Option<XdgActivationV1>,
    waiting: Waiting<M>,
}

/// A token asked for: which asking it answers.
pub struct Asked(u32);

impl<M> Activation<M> {
    pub(crate) fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Self {
        // For the stand: a compositor that has none of it.
        let off = std::env::var("YOKOSO_ACTIVATION").as_deref() == Ok("off");
        let manager = (!off).then(|| globals.bind(qh, 1..=1, Silent).ok()).flatten();
        Self {
            manager,
            waiting: Waiting::default(),
        }
    }
}

impl<S: Shell> Ui<S> {
    /// Asks for an activation token for what the input just now on `key`
    /// opens or brings to the front. `then` makes the shell's message of
    /// the answer: the token, or None where there is none to be had.
    pub fn activation_token(&mut self, key: S::Key, then: impl FnOnce(Option<String>) -> S::Message + 'static) {
        let (Some(manager), Some(surface), Some(seat)) = (&self.activation.manager, self.wl_surface(key), self.seat())
        else {
            let _ = self.sender.send(then(None));
            return;
        };
        let id = self.activation.waiting.add(Box::new(then));
        let token = manager.get_activation_token(&self.qh, Asked(id));
        token.set_serial(self.serial, &seat);
        token.set_surface(&surface);
        token.commit();
        let _ = self.handle.insert_source(Timer::from_duration(WAIT), move |_, _, app| {
            if let Some(then) = app.ui.activation.waiting.take(id) {
                tracing::debug!("no activation token in time");
                token.destroy();
                app.shell.message(&mut app.ui, then(None));
            }
            TimeoutAction::Drop
        });
    }
}

impl<S: Shell> Dispatch2<XdgActivationTokenV1, App<S>> for Asked {
    fn event(
        &self,
        app: &mut App<S>,
        token: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token: given } = event {
            token.destroy();
            if let Some(then) = app.ui.activation.waiting.take(self.0) {
                app.shell.message(&mut app.ui, then(Some(given)));
            }
        }
    }
}

impl<S: Shell> Dispatch2<XdgActivationV1, App<S>> for Silent {
    fn event(
        &self,
        _: &mut App<S>,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::Waiting;

    #[test]
    fn an_answer_goes_to_the_one_that_asked_and_only_once() {
        let mut waiting: Waiting<String> = Waiting::default();
        let first = waiting.add(Box::new(|token| format!("first {token:?}")));
        let second = waiting.add(Box::new(|token| format!("second {token:?}")));
        let answered = waiting.take(second).map(|then| then(Some("abc".into())));
        assert_eq!(answered.as_deref(), Some("second Some(\"abc\")"));
        // The time running out after the answer, or the answer after it:
        // nothing waits any more.
        assert!(waiting.take(second).is_none());
        let timed_out = waiting.take(first).map(|then| then(None));
        assert_eq!(timed_out.as_deref(), Some("first None"));
        assert!(waiting.list.is_empty());
    }
}
