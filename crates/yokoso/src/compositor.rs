//! What the shell asks of the compositor. Niri is the only one so far.
//! Calls that talk to it go through here, not straight to its socket.

use serde_json::{Value, json};

use crate::niri;

/// Windows, workspaces, outputs, a cast, and leaving the session.
pub trait Compositor {
    fn focus_workspace(&self, id: u64);
    fn focus_window(&self, id: u64);
    fn close_window(&self, id: u64);
    fn workspace_up(&self);
    fn workspace_down(&self);
    fn switch_layout(&self, which: &str);
    fn stop_cast(&self, session_id: u64);
    fn power_off_monitors(&self);
    fn quit(&self);
    fn perform(&self, action: Value);
}

/// The compositor this build talks to.
pub fn desktop() -> &'static dyn Compositor {
    &Niri
}

/// The niri socket.
#[derive(Clone, Copy, Debug, Default)]
pub struct Niri;

impl Niri {
    pub fn focus_workspace(&self, id: u64) {
        self.perform(json!({ "FocusWorkspace": { "reference": { "Id": id } } }));
    }

    pub fn focus_window(&self, id: u64) {
        self.perform(json!({ "FocusWindow": { "id": id } }));
    }

    pub fn close_window(&self, id: u64) {
        self.perform(json!({ "CloseWindow": { "id": id } }));
    }

    pub fn workspace_up(&self) {
        self.perform(json!({ "FocusWorkspaceUp": {} }));
    }

    pub fn workspace_down(&self) {
        self.perform(json!({ "FocusWorkspaceDown": {} }));
    }

    pub fn switch_layout(&self, which: &str) {
        self.perform(json!({ "SwitchLayout": { "layout": which } }));
    }

    pub fn stop_cast(&self, session_id: u64) {
        self.perform(json!({ "StopCast": { "session_id": session_id } }));
    }

    pub fn power_off_monitors(&self) {
        self.perform(json!({ "PowerOffMonitors": {} }));
    }

    pub fn quit(&self) {
        self.perform(json!({ "Quit": { "skip_confirmation": true } }));
    }

    pub fn perform(&self, action: Value) {
        niri::act(action);
    }
}

impl Compositor for Niri {
    fn focus_workspace(&self, id: u64) {
        Niri::focus_workspace(self, id);
    }

    fn focus_window(&self, id: u64) {
        Niri::focus_window(self, id);
    }

    fn close_window(&self, id: u64) {
        Niri::close_window(self, id);
    }

    fn workspace_up(&self) {
        Niri::workspace_up(self);
    }

    fn workspace_down(&self) {
        Niri::workspace_down(self);
    }

    fn switch_layout(&self, which: &str) {
        Niri::switch_layout(self, which);
    }

    fn stop_cast(&self, session_id: u64) {
        Niri::stop_cast(self, session_id);
    }

    fn power_off_monitors(&self) {
        Niri::power_off_monitors(self);
    }

    fn quit(&self) {
        Niri::quit(self);
    }

    fn perform(&self, action: Value) {
        Niri::perform(self, action);
    }
}
