//! What the stand-ins for the machine's services share. Each of them owns a
//! service's real name on the bus the stand gives as the system's, and
//! serves its real interfaces at their real paths; beside them, at the
//! service's own path, `org.yokoso.Stand`: what a test sets, the signals it
//! has sent, and the calls the stand-in took, to read back.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{Connection, OwnedVariant, Variant};

/// Properties by their real names, each kept as the type it has on the bus.
pub type Props = HashMap<&'static str, OwnedVariant>;

/// A value as a property holds it.
pub fn own<'a>(value: impl Into<Variant<'a>>) -> OwnedVariant {
    value.into().try_into_owned().expect("a plain value")
}

/// The calls a stand-in took, the oldest first; each is said on stdout as
/// it comes, so the stand-in's log reads in the same order.
#[derive(Clone, Default)]
pub struct Calls(Arc<Mutex<Vec<String>>>);

impl Calls {
    pub fn note(&self, line: impl Into<String>) {
        let line = line.into();
        let mut calls = self.0.lock().unwrap();
        println!("{line}");
        calls.push(line);
    }

    pub fn list(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// The bus the stand gives as the system's. Where none is given there is
/// nothing to stand in for: the machine's own bus is never asked.
pub async fn bus() -> zbus::Result<Connection> {
    if std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_none() {
        return Err(zbus::Error::Failure(
            "DBUS_SYSTEM_BUS_ADDRESS is not set: a stand-in serves the stand's bus only".into(),
        ));
    }
    Connection::system().await
}

/// Takes `names`, then serves until the bus goes.
pub async fn serve(bus: &Connection, names: &[&str]) -> zbus::Result<()> {
    for name in names {
        bus.request_name(*name).await?;
        println!("serving {name}");
    }
    bus.closed().await;
    println!("the bus went");
    Ok(())
}

/// Says the properties in `values` changed, with what they are now, as the
/// services do: one signal for all that changed at once, none for nothing.
pub async fn changed(bus: &Connection, path: &str, interface: &str, values: &Props) {
    if values.is_empty() {
        return;
    }
    let sent = bus
        .emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(interface, values, Vec::<&str>::new()),
        )
        .await;
    if let Err(error) = sent {
        println!("no PropertiesChanged from {path}: {error}");
    }
}
