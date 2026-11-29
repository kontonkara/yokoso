//! The screen's backlight: how bright it is, as the kernel says. It tells
//! each change itself, whatever made it (keys, an app, the dimming when idle),
//! through `actual_brightness`: a read, then a wait on it for the next. Nothing
//! is asked on a timer. YOKOSO_BACKLIGHT names a pipe to read levels from
//! instead, a line each, for the stand.

use std::{
    io::{BufRead, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{OnceLock, mpsc},
    time::Duration,
};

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
    let device = device().ok_or("no backlight")?;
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
                    None => return,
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
