//! Failed systemd units indicator: watches `org.freedesktop.systemd1.Manager`
//! on both the system and session D-Bus buses, reading failed unit names once
//! and then only when systemd signals a property change (`NFailedUnits` or
//! `SystemState`). Never polls on a timer.

use futures_util::{StreamExt, stream::select_all};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

const DEST: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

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

async fn failed_on(bus: &Connection, prefix: &str) -> Vec<String> {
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
    let mut names: Vec<String> = rows
        .into_iter()
        .map(|row| {
            if prefix.is_empty() {
                row.0
            } else {
                format!("{prefix}{}", row.0)
            }
        })
        .collect();
    names.sort();
    names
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

async fn run(send: &impl Fn(Vec<String>) -> bool) -> zbus::Result<()> {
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
    let mut last: Option<Vec<String>> = None;
    loop {
        let mut all = Vec::new();
        if let Some(bus) = &system {
            all.extend(failed_on(bus, "").await);
        }
        if let Some(bus) = &session {
            all.extend(failed_on(bus, "user:").await);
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
pub fn listen(send: impl Fn(Vec<String>) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("units".into()).spawn(move || {
        if let Err(error) = zbus::block_on(run(&send)) {
            tracing::warn!(%error, "systemd units watcher stopped");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for systemd units");
    }
}
