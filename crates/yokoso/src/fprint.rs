//! Optional `fprintd` fingerprint authentication client on the system D-Bus.
//! Claims the default reader only if `fprintd` is available and the user has
//! enrolled fingers; otherwise returns `Unavailable(None)` silently.

use futures_util::{StreamExt, stream::select_all};
use zbus::{Connection, OwnedObjectPath, Proxy};

const FPRINT: &str = "net.reactivated.Fprint";
const MANAGER_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER_IFACE: &str = "net.reactivated.Fprint.Manager";
const DEVICE_IFACE: &str = "net.reactivated.Fprint.Device";

/// Maximum consecutive non-matching fingerprint scans before stopping verification.
const MAX_ATTEMPTS: u8 = 5;

/// Events emitted by the background `fprintd` verifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Reader claimed and actively listening for a finger scan.
    Ready,
    /// Fingerprint verified successfully.
    Matched,
    /// Non-matching scan or sensor retry hint while still listening.
    Retry { message: String, wrong: bool },
    /// Reader unavailable, no enrolled fingers, or verification ended.
    Unavailable(Option<String>),
}

/// Classification of one `VerifyStatus(result, done)` signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Matched,
    NoMatch,
    Retry(&'static str),
    Unavailable,
}

/// Maps a `net.reactivated.Fprint.Device.VerifyStatus` result code to a verdict.
pub fn classify(result: &str, done: bool) -> Verdict {
    match result {
        "verify-match" => Verdict::Matched,
        "verify-no-match" => Verdict::NoMatch,
        "verify-retry-scan" => Verdict::Retry("Scan finger again"),
        "verify-swipe-too-short" => Verdict::Retry("Swipe was too short"),
        "verify-finger-not-centered" => Verdict::Retry("Center finger on sensor"),
        "verify-remove-and-retry" => Verdict::Retry("Remove finger and try again"),
        "verify-disconnected" | "verify-unknown-error" => Verdict::Unavailable,
        _ if done => Verdict::Unavailable,
        _ => Verdict::Retry("Try finger again"),
    }
}

/// Handle keeping fingerprint verification alive; dropping it stops verification
/// and releases the reader cleanly.
pub struct Guard {
    stop: async_channel::Sender<()>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        self.stop.close();
    }
}

/// Starts background `fprintd` verification for `user`.
pub fn start(user: String, send: impl Fn(Said) -> bool + Send + 'static) -> Option<Guard> {
    let (stop_tx, stop_rx) = async_channel::bounded::<()>(1);
    let spawned = std::thread::Builder::new().name("fprintd".into()).spawn(move || {
        let _ = zbus::block_on(run(user, stop_rx, &send));
    });
    match spawned {
        Ok(_) => Some(Guard { stop: stop_tx }),
        Err(error) => {
            tracing::debug!(%error, "could not spawn fprintd thread");
            None
        }
    }
}

enum Wake {
    Status(String, bool),
    Stop,
}

async fn run(user: String, stop: async_channel::Receiver<()>, send: &impl Fn(Said) -> bool) -> zbus::Result<()> {
    let Ok(bus) = Connection::system().await else {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    };
    let Ok(manager) = Proxy::new(&bus, FPRINT, MANAGER_PATH, MANAGER_IFACE).await else {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    };
    let Ok(device_path) = manager.call::<_, _, OwnedObjectPath>("GetDefaultDevice", &()).await else {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    };
    let Ok(device) = Proxy::new(&bus, FPRINT, device_path, DEVICE_IFACE).await else {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    };
    let enrolled: Vec<String> = match device.call("ListEnrolledFingers", &(user.as_str(),)).await {
        Ok(list) => list,
        Err(_) => {
            let _ = send(Said::Unavailable(None));
            return Ok(());
        }
    };
    if enrolled.is_empty() {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    }
    if device.call_method("Claim", &(user.as_str(),)).await.is_err() {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    }

    let outcome = verify_loop(&device, stop, send).await;
    let _ = device.call_method("VerifyStop", &()).await;
    let _ = device.call_method("Release", &()).await;
    outcome
}

async fn verify_loop(
    device: &Proxy<'_>,
    stop: async_channel::Receiver<()>,
    send: &impl Fn(Said) -> bool,
) -> zbus::Result<()> {
    let signals = device.receive_signal("VerifyStatus").await?;
    let mut wakes = select_all([
        signals
            .filter_map(|signal| async move {
                let (result, done): (String, bool) = signal.body().deserialize().ok()?;
                Some(Wake::Status(result, done))
            })
            .boxed(),
        stop.clone().map(|()| Wake::Stop).boxed(),
    ]);

    if device.call_method("VerifyStart", &("any",)).await.is_err() {
        let _ = send(Said::Unavailable(None));
        return Ok(());
    }
    if !send(Said::Ready) {
        return Ok(());
    }

    let mut attempts: u8 = 0;
    while let Some(wake) = wakes.next().await {
        match wake {
            Wake::Stop => break,
            Wake::Status(result, done) => match classify(&result, done) {
                Verdict::Matched => {
                    let _ = send(Said::Matched);
                    break;
                }
                Verdict::NoMatch => {
                    attempts = attempts.saturating_add(1);
                    if attempts >= MAX_ATTEMPTS {
                        let _ = send(Said::Unavailable(Some("Too many fingerprint attempts".into())));
                        break;
                    }
                    if !send(Said::Retry {
                        message: "Fingerprint did not match".into(),
                        wrong: true,
                    }) {
                        break;
                    }
                    if done {
                        let _ = device.call_method("VerifyStop", &()).await;
                        if stop.is_closed() || !stop.is_empty() {
                            break;
                        }
                        if device.call_method("VerifyStart", &("any",)).await.is_err() {
                            let _ = send(Said::Unavailable(None));
                            break;
                        }
                    }
                }
                Verdict::Retry(msg) => {
                    if !send(Said::Retry {
                        message: msg.into(),
                        wrong: false,
                    }) {
                        break;
                    }
                    if done {
                        let _ = device.call_method("VerifyStop", &()).await;
                        if stop.is_closed() || !stop.is_empty() {
                            break;
                        }
                        if device.call_method("VerifyStart", &("any",)).await.is_err() {
                            let _ = send(Said::Unavailable(None));
                            break;
                        }
                    }
                }
                Verdict::Unavailable => {
                    let _ = send(Said::Unavailable(None));
                    break;
                }
            },
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_fprintd_verify_statuses() {
        assert_eq!(classify("verify-match", true), Verdict::Matched);
        assert_eq!(classify("verify-no-match", true), Verdict::NoMatch);
        assert_eq!(
            classify("verify-retry-scan", false),
            Verdict::Retry("Scan finger again")
        );
        assert_eq!(
            classify("verify-finger-not-centered", false),
            Verdict::Retry("Center finger on sensor")
        );
        assert_eq!(classify("verify-disconnected", true), Verdict::Unavailable);
        assert_eq!(classify("verify-unknown-error", true), Verdict::Unavailable);
        assert_eq!(classify("custom-transient", false), Verdict::Retry("Try finger again"));
        assert_eq!(classify("custom-terminal", true), Verdict::Unavailable);
    }
}
