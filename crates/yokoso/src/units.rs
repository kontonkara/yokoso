//! Failed systemd units indicator: watches `org.freedesktop.systemd1.Manager`
//! on both the system and session D-Bus buses, reading failed units once and
//! then only when systemd signals a property change (`NFailedUnits` or
//! `SystemState`). Never polls on a timer.

use std::process::{Command, Stdio};

use futures_util::{StreamExt, stream::select_all};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

const DEST: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// A failed systemd unit from either the system or user manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedUnit {
    pub name: String,
    pub description: String,
    pub user: bool,
}

impl FailedUnit {
    /// Unique key distinguishing user and system units of the same name.
    pub fn key(&self) -> String {
        if self.user {
            format!("user:{}", self.name)
        } else {
            self.name.clone()
        }
    }
}

type UnitRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    zbus::OwnedObjectPath,
    u32,
    String,
    zbus::OwnedObjectPath,
);

async fn failed_on(bus: &Connection, user: bool) -> Vec<FailedUnit> {
    let Ok(proxy) = Proxy::new(bus, DEST, PATH, MANAGER).await else {
        return Vec::new();
    };
    let Ok(reply) = proxy
        .call_method("ListUnitsByPatterns", &(Vec::<&str>::new(), vec!["failed"]))
        .await
    else {
        return Vec::new();
    };
    let Ok(rows) = reply.body().deserialize::<Vec<UnitRow>>() else {
        return Vec::new();
    };
    let mut out: Vec<FailedUnit> = rows
        .into_iter()
        .map(|row| FailedUnit {
            name: row.0,
            description: row.1,
            user,
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

async fn watch_bus(bus: &Connection) -> zbus::Result<MessageStream> {
    let proxy = Proxy::new(bus, DEST, PATH, MANAGER).await?;
    let _ = proxy.call_method("Subscribe", &()).await;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(PATH)
        .build()?;
    MessageStream::for_match_rule(rule, bus, None).await
}

async fn run(send: &impl Fn(Vec<FailedUnit>) -> bool) -> zbus::Result<()> {
    let system = Connection::system().await.ok();
    let session = Connection::session().await.ok();
    let mut streams = Vec::new();
    if let Some(bus) = &system
        && let Ok(stream) = watch_bus(bus).await
    {
        streams.push(stream.map(|_| ()).boxed());
    }
    if let Some(bus) = &session
        && let Ok(stream) = watch_bus(bus).await
    {
        streams.push(stream.map(|_| ()).boxed());
    }
    if streams.is_empty() {
        return Ok(());
    }
    let mut wakes = select_all(streams);
    let mut last: Option<Vec<FailedUnit>> = None;
    loop {
        let mut all = Vec::new();
        if let Some(bus) = &system {
            all.extend(failed_on(bus, false).await);
        }
        if let Some(bus) = &session {
            all.extend(failed_on(bus, true).await);
        }
        if last.as_ref() != Some(&all) {
            if !send(all.clone()) {
                return Ok(());
            }
            last = Some(all);
        }
        if wakes.next().await.is_none() {
            return Ok(());
        }
    }
}

/// Watches failed systemd units on a background thread and calls `send`
/// whenever the list changes.
pub fn listen(send: impl Fn(Vec<FailedUnit>) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("units".into()).spawn(move || {
        if let Err(error) = zbus::block_on(run(&send)) {
            tracing::warn!(%error, "systemd units watcher stopped");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for systemd units");
    }
}

fn run_systemctl(user: bool, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new("systemctl");
    if user {
        cmd.arg("--user");
    }
    cmd.args(args).stdin(Stdio::null());
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if err.is_empty() {
            format!("systemctl exited with {}", out.status)
        } else {
            err
        })
    }
}

/// Restarts a failed systemd unit.
pub fn restart(unit: &FailedUnit) -> Result<(), String> {
    run_systemctl(unit.user, &["restart", &unit.name])
}

/// Resets the failed state of a single systemd unit.
pub fn clear(unit: &FailedUnit) -> Result<(), String> {
    run_systemctl(unit.user, &["reset-failed", &unit.name])
}

/// Resets all failed units across whichever scopes currently have failures.
pub fn clear_all(units: &[FailedUnit]) -> Result<(), String> {
    let has_system = units.iter().any(|u| !u.user);
    let has_user = units.iter().any(|u| u.user);
    if has_system {
        run_systemctl(false, &["reset-failed"])?;
    }
    if has_user {
        run_systemctl(true, &["reset-failed"])?;
    }
    Ok(())
}

/// Reads the last 10 journal lines for `unit`.
pub fn journal(unit: &FailedUnit) -> String {
    let mut cmd = Command::new("journalctl");
    if unit.user {
        cmd.arg("--user");
    }
    cmd.args(["-u", &unit.name, "-n", "10", "--no-pager", "-o", "cat"])
        .stdin(Stdio::null());
    match cmd.output() {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if text.is_empty() {
                "No recent journal entries.".into()
            } else {
                text
            }
        }
        Err(error) => format!("Could not read journal: {error}"),
    }
}
