//! One command the user configures. A bar script, a control-center tile,
//! and a launcher mode each carry their own fields, and each of those is
//! this: a shell command to read, and optional commands for a press.

use std::process::{Command, Stdio};

use crate::config::{BarScript, Custom, CustomTile};

/// What the three config tables have in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub id: String,
    /// Prints the current value. Empty output hides a script.
    pub read: String,
    /// Seconds between reads. `0` reads once. Ignored when `stream` is set.
    pub every: u64,
    /// Keep `read` running and take each stdout line as a new value.
    pub stream: bool,
    pub press: String,
    pub secondary: String,
    pub scroll: String,
}

impl Hook {
    pub fn from_script(script: &BarScript) -> Self {
        Self {
            id: script.name.clone(),
            read: script.command.clone(),
            every: script.every,
            stream: script.signal,
            press: script.on_click.clone(),
            secondary: script.on_right_click.clone(),
            scroll: script.on_scroll.clone(),
        }
    }

    pub fn from_tile(tile: &CustomTile) -> Self {
        Self {
            id: tile.id.clone(),
            read: tile.state.clone(),
            every: 0,
            stream: false,
            press: tile.on_click.clone(),
            secondary: String::new(),
            scroll: String::new(),
        }
    }

    /// A launcher mode lists rows from `list` and runs `run`.
    pub fn from_mode(mode: &Custom) -> Self {
        Self {
            id: mode.name.clone(),
            read: mode.list.clone(),
            every: 0,
            stream: false,
            press: mode.run.clone(),
            secondary: String::new(),
            scroll: String::new(),
        }
    }
}

/// Runs `command` with `sh -c` and returns whether it exited 0 and its stdout.
pub fn run(command: &str) -> Option<(bool, String)> {
    if command.trim().is_empty() {
        return None;
    }
    let out = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// Runs `command` and waits, throwing away its output.
pub fn spawn(command: &str) {
    if command.trim().is_empty() {
        return;
    }
    let _ = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_and_a_tile_are_the_same_hook() {
        let script = BarScript {
            name: "cpu".into(),
            command: "echo 1".into(),
            every: 3,
            signal: true,
            on_click: "htop".into(),
            on_scroll: "echo".into(),
            ..BarScript::default()
        };
        let hook = Hook::from_script(&script);
        assert_eq!(hook.id, "cpu");
        assert!(hook.stream);
        assert_eq!(hook.scroll, "echo");
        let tile = CustomTile {
            id: "vpn".into(),
            state: "true".into(),
            on_click: "toggle".into(),
            ..CustomTile::default()
        };
        assert_eq!(Hook::from_tile(&tile).press, "toggle");
        assert_eq!(Hook::from_tile(&tile).read, "true");
    }
}
