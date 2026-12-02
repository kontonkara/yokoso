//! The screen's backlight: how bright it is, as the kernel says. It tells
//! each change itself, whatever made it (keys, an app, the dimming when idle),
//! through `actual_brightness`: a read, then a wait on it for the next. Nothing
//! is asked on a timer. YOKOSO_BACKLIGHT names a pipe to read levels from
//! instead, a line each, for the stand.

use std::{
    io::{BufRead, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};

type DdcNotify = Mutex<Option<Box<dyn Fn(f32) -> bool + Send>>>;
static DDC_NOTIFY: OnceLock<DdcNotify> = OnceLock::new();

/// Parses `ddcutil --terse getvcp 10` output (`VCP 10 C <current> <max>`).
fn parse_ddc_vcp(stdout: &str) -> Option<f32> {
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("VCP") && parts.next() == Some("10") && parts.next() == Some("C") {
            let cur: f32 = parts.next()?.parse().ok()?;
            let max: f32 = parts.next()?.parse().ok()?;
            if max > 0.0 {
                return Some((cur / max).clamp(0.0, 1.0));
            }
        }
    }
    None
}

fn ddc_read() -> Option<f32> {
    let out = Command::new("ddcutil")
        .args(["--terse", "getvcp", "10"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_ddc_vcp(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

fn ddc_write(level: f32) -> Result<(), String> {
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u32;
    let status = Command::new("ddcutil")
        .args(["setvcp", "10", &pct.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("ddcutil exited with {status}"));
    }
    if let Some(lock) = DDC_NOTIFY.get()
        && let Ok(guard) = lock.lock()
        && let Some(notify) = guard.as_ref()
    {
        let _ = notify(pct as f32 / 100.0);
    }
    Ok(())
}

/// The device: the firmware's over the platform's over a driver's own, as
/// the kernel's documentation orders them.
fn device() -> Option<PathBuf> {
    let mut all: Vec<(u8, PathBuf)> = std::fs::read_dir("/sys/class/backlight")
        .ok()?
        .flatten()
        .map(|entry| {
            let kind = std::fs::read_to_string(entry.path().join("type")).unwrap_or_default();
            let rank = match kind.trim() {
                "firmware" => 0,
                "platform" => 1,
                _ => 2,
            };
            (rank, entry.path())
        })
        .collect();
    all.sort();
    all.into_iter().next().map(|(_, path)| path)
}

fn number(path: &Path) -> Option<f32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Waits on `device`'s brightness, sending each change as a share of the
/// most, 0 to 1. Returns when it can't be read, or `send` says to stop.
fn watch(device: &Path, send: &impl Fn(f32) -> bool) -> bool {
    let Some(most) = number(&device.join("max_brightness")).filter(|most| *most > 0.0) else {
        return true;
    };
    let Ok(mut file) = std::fs::File::open(device.join("actual_brightness")) else {
        return true;
    };
    let mut last = None;
    loop {
        let mut text = String::new();
        if file.rewind().is_err() || file.read_to_string(&mut text).is_err() {
            return true;
        }
        if let Ok(now) = text.trim().parse::<f32>() {
            let level = (now / most).clamp(0.0, 1.0);
            if last != Some(level) {
                if !send(level) {
                    return false;
                }
                last = Some(level);
            }
        }
        // The kernel wakes this as the brightness changes.
        let mut fds = [rustix::event::PollFd::new(&file, rustix::event::PollFlags::PRI)];
        if rustix::event::poll(&mut fds, None).is_err() {
            return true;
        }
    }
}

/// Levels from a pipe, a line each, as the stand writes them.
fn watch_pipe(path: &Path, send: &impl Fn(f32) -> bool) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return true;
    };
    for line in std::io::BufReader::new(file).lines() {
        let Ok(line) = line else { return true };
        if let Ok(level) = line.trim().parse::<f32>()
            && !send(level.clamp(0.0, 1.0))
        {
            return false;
        }
    }
    true
}

/// Asks for the backlight at `level`, a share of its most: of logind, which
/// writes it for the session's own user. Asked faster than that goes, as by a
/// slider held, only the last counts. What came of it is heard as the
/// kernel tells the change.
pub fn set(level: f32) {
    static ASKS: OnceLock<mpsc::Sender<f32>> = OnceLock::new();
    let asks = ASKS.get_or_init(|| {
        let (sender, asked) = mpsc::channel::<f32>();
        let spawned = std::thread::Builder::new().name("backlight-set".into()).spawn(move || {
            while let Ok(mut level) = asked.recv() {
                while let Ok(later) = asked.try_recv() {
                    level = later;
                }
                if let Err(error) = write(level.clamp(0.0, 1.0)) {
                    tracing::warn!(%error, "the backlight was not set");
                }
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to set the backlight on");
        }
        sender
    });
    let _ = asks.send(level);
}

/// Has `level` written: to the stand's pipe as a line, which is heard back
/// as the level; else by logind, never all the way dark.
fn write(level: f32) -> Result<(), String> {
    if let Some(pipe) = std::env::var_os("YOKOSO_BACKLIGHT") {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(pipe)
            .map_err(|error| error.to_string())?;
        return writeln!(file, "{level:.2}").map_err(|error| error.to_string());
    }
    let Some(device) = device() else {
        return ddc_write(level);
    };
    let most = number(&device.join("max_brightness")).ok_or("no most to it")?;
    let name = device
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let value = (level * most).round().max(1.0) as u32;
    zbus::block_on(async {
        let bus = zbus::Connection::system().await?;
        bus.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1/session/auto",
            Some("org.freedesktop.login1.Session"),
            "SetBrightness",
            &("backlight", name.as_str(), value),
        )
        .await?;
        Ok::<(), zbus::Error>(())
    })
    .map_err(|error| error.to_string())
}

/// Watches the backlight on a thread of its own; without one, nothing is
/// sent and the thread ends.
pub fn listen(send: impl Fn(f32) -> bool + Send + 'static) {
    let pipe = std::env::var_os("YOKOSO_BACKLIGHT").map(PathBuf::from);
    let spawned = std::thread::Builder::new().name("backlight".into()).spawn(move || {
        loop {
            let goes_on = match &pipe {
                Some(pipe) => watch_pipe(pipe, &send),
                None => match device() {
                    Some(device) => watch(&device, &send),
                    None => {
                        if let Some(level) = ddc_read()
                            && send(level)
                        {
                            let lock = DDC_NOTIFY.get_or_init(|| Mutex::new(None));
                            if let Ok(mut guard) = lock.lock() {
                                *guard = Some(Box::new(send));
                            }
                        }
                        return;
                    }
                },
            };
            if !goes_on {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for the backlight");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ddcutil_terse_vcp_output() {
        assert_eq!(parse_ddc_vcp("VCP 10 C 65 100\n"), Some(0.65));
        assert_eq!(parse_ddc_vcp("VCP 10 C 0 100"), Some(0.0));
        assert_eq!(parse_ddc_vcp("VCP 10 C 120 100"), Some(1.0));
        assert_eq!(parse_ddc_vcp("Display not found\n"), None);
    }
}
