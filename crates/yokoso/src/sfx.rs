//! Optional UI feedback sounds played asynchronously via `pw-play`.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::config::Sounds;

/// Shell event cues that can trigger a feedback sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Notification,
    Screenshot,
    Timer,
}

impl Cue {
    fn candidates(self) -> &'static [&'static str] {
        match self {
            Self::Notification => &["message-new-instant.oga", "message.oga", "bell.oga"],
            Self::Screenshot => &["camera-shutter.oga", "screen-capture.oga"],
            Self::Timer => &["alarm-clock-elapsed.oga", "complete.oga", "bell.oga"],
        }
    }

    fn custom_path(self, config: &Sounds) -> &str {
        match self {
            Self::Notification => &config.notification,
            Self::Screenshot => &config.screenshot,
            Self::Timer => &config.timer,
        }
    }
}

/// Resolves the sound file path for `cue`, preferring the configured custom
/// path and falling back to standard freedesktop sound theme files.
pub fn resolve(config: &Sounds, cue: Cue) -> Option<PathBuf> {
    let custom = cue.custom_path(config).trim();
    if !custom.is_empty() {
        let path = expand_tilde(custom);
        return path.is_file().then_some(path);
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_DATA_DIRS")
        .map(|raw| std::env::split_paths(&raw).collect())
        .unwrap_or_default();
    for fallback in ["/run/current-system/sw/share", "/usr/share"] {
        let p = PathBuf::from(fallback);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    for dir in dirs {
        let base = dir.join("sounds/freedesktop/stereo");
        for file in cue.candidates() {
            let candidate = base.join(file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return Path::new(&home).join(rest);
    }
    PathBuf::from(raw)
}

/// Plays `cue` in a background thread via `pw-play` when `config.enabled` is true.
pub fn play(config: &Sounds, cue: Cue) {
    if !config.enabled {
        return;
    }
    let Some(path) = resolve(config, cue) else {
        return;
    };
    let volume = config.volume.clamp(0.0, 1.0);
    std::thread::spawn(move || {
        let _ = Command::new("pw-play")
            .args(["--volume", &format!("{volume:.2}")])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_sound_path_resolves_only_when_present() {
        let dir = std::env::temp_dir().join(format!("yokoso-sfx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ding.oga");
        std::fs::write(&file, b"").unwrap();

        let cfg = Sounds {
            enabled: true,
            notification: file.display().to_string(),
            ..Sounds::default()
        };
        assert_eq!(resolve(&cfg, Cue::Notification), Some(file.clone()));

        let missing = Sounds {
            enabled: true,
            notification: dir.join("nope.oga").display().to_string(),
            ..Sounds::default()
        };
        assert_eq!(resolve(&missing, Cue::Notification), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
