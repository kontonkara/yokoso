//! The radios' switches, from `/dev/rfkill`: airplane mode, as the system
//! has it, is every radio blocked, by a key or a switch or in software. The
//! kernel tells each radio as it is opened and each change after; nothing is
//! asked on a timer.

use std::{
    collections::HashMap,
    io::{Read, Write},
    time::Duration,
};

/// One event, as the kernel's `struct rfkill_event` has it: the radio's
/// index, its kind, what happened, and whether software or hardware blocks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub idx: u32,
    pub op: u8,
    pub soft: bool,
    pub hard: bool,
}

/// The size of an event as first made: what a read asks for, whatever the
/// kernel adds after it.
const SIZE: usize = 8;
const ADD: u8 = 0;
const DEL: u8 = 1;
const CHANGE: u8 = 2;
/// Every radio at once: what is asked of the kernel, never told by it.
const CHANGE_ALL: u8 = 3;

impl Event {
    pub fn parse(bytes: &[u8; SIZE]) -> Self {
        Self {
            idx: u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            op: bytes[5],
            soft: bytes[6] != 0,
            hard: bytes[7] != 0,
        }
    }
}

/// The radios as the events so far say: each blocked or not.
#[derive(Default)]
pub struct Radios {
    blocked: HashMap<u32, bool>,
}

impl Radios {
    pub fn take(&mut self, event: Event) {
        match event.op {
            ADD | CHANGE => {
                self.blocked.insert(event.idx, event.soft || event.hard);
            }
            DEL => {
                self.blocked.remove(&event.idx);
            }
            // The kernel answers this with each radio's own change; a pipe
            // standing in for it hands it back as it was written.
            CHANGE_ALL => {
                for blocked in self.blocked.values_mut() {
                    *blocked = event.soft;
                }
            }
            _ => {}
        }
    }

    /// Airplane mode: radios there are, and every one blocked.
    pub fn airplane(&self) -> bool {
        !self.blocked.is_empty() && self.blocked.values().all(|blocked| *blocked)
    }
}

/// Where the radios' switches are: YOKOSO_RFKILL names another file, for the
/// stand. Unit tests have none but that: never the machine's.
fn path() -> Option<String> {
    match std::env::var("YOKOSO_RFKILL") {
        Ok(path) => Some(path),
        Err(_) if cfg!(test) => None,
        Err(_) => Some("/dev/rfkill".into()),
    }
}

/// Asks the kernel to block every radio in software, or to let them all go:
/// airplane mode on or off. What came of it is heard as the radios change.
pub fn set_airplane(on: bool) {
    let mut event = [0u8; SIZE];
    event[5] = CHANGE_ALL;
    event[6] = u8::from(on);
    let Some(path) = path() else {
        return;
    };
    // On a thread of its own: a pipe waits to be opened at its other end.
    let spawned = std::thread::Builder::new().name("rfkill-set".into()).spawn(move || {
        let written = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .and_then(|mut file| file.write_all(&event));
        if let Err(error) = written {
            tracing::warn!(%error, "the radios could not be switched");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread to switch the radios on");
    }
}

/// Watches the radios on a thread of its own: `send` hears whether airplane
/// mode is on, at first and on each change. Where `/dev/rfkill` can't be
/// read, it is off, and tried again a while later. YOKOSO_RFKILL names
/// another file to read, for the stand.
pub fn listen(send: impl Fn(bool) -> bool + Send + 'static) {
    let Some(path) = path() else {
        return;
    };
    let spawned = std::thread::Builder::new().name("rfkill".into()).spawn(move || {
        let mut said = false;
        loop {
            match std::fs::File::open(&path) {
                Ok(mut file) => {
                    let mut radios = Radios::default();
                    let mut last = None;
                    let mut bytes = [0u8; SIZE];
                    while file.read_exact(&mut bytes).is_ok() {
                        radios.take(Event::parse(&bytes));
                        let now = radios.airplane();
                        if last != Some(now) {
                            if !send(now) {
                                return;
                            }
                            last = Some(now);
                        }
                    }
                }
                Err(error) if !said => {
                    tracing::info!(%error, path, "no radio switches: no airplane mode");
                    said = true;
                }
                Err(_) => {}
            }
            if !send(false) {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for the radio switches");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(idx: u32, op: u8, soft: bool, hard: bool) -> Event {
        let mut bytes = [0u8; SIZE];
        bytes[..4].copy_from_slice(&idx.to_ne_bytes());
        bytes[4] = 1;
        bytes[5] = op;
        bytes[6] = u8::from(soft);
        bytes[7] = u8::from(hard);
        Event::parse(&bytes)
    }

    #[test]
    fn airplane_mode_is_every_radio_blocked() {
        let mut radios = Radios::default();
        assert!(!radios.airplane(), "no radios at all");
        radios.take(event(0, ADD, false, false));
        radios.take(event(1, ADD, true, false));
        assert!(!radios.airplane(), "Wi-Fi on, Bluetooth off");
        radios.take(event(0, CHANGE, true, false));
        assert!(radios.airplane(), "both blocked in software");
        radios.take(event(0, CHANGE, false, true));
        assert!(radios.airplane(), "one by a switch");
        radios.take(event(1, DEL, false, false));
        radios.take(event(0, CHANGE, false, false));
        assert!(!radios.airplane());
    }

    #[test]
    fn a_test_never_reaches_the_machines_switches() {
        assert_ne!(path().as_deref(), Some("/dev/rfkill"));
    }

    #[test]
    fn every_radio_asked_at_once_is_each_of_them() {
        let mut radios = Radios::default();
        radios.take(event(0, ADD, false, false));
        radios.take(event(1, ADD, true, false));
        radios.take(event(0, CHANGE_ALL, true, false));
        assert!(radios.airplane());
        radios.take(event(0, CHANGE_ALL, false, false));
        assert!(!radios.airplane());
    }
}
