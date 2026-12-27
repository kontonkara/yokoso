//! User-defined bar script modules (`[[bar.scripts]]`).

use std::process::{Command, Stdio};

use yokoso_ui::el::{Edges, El, Ink, Type};

use super::Msg;

/// How loudly a script wants to be drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Normal,
    Warning,
    Critical,
}

/// Parsed output of a bar script command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    pub tooltip: String,
    pub icon: Option<&'static str>,
    pub level: Level,
}

/// Parses stdout from a bar script command.
///
/// Supports either plain text (first non-empty line) or JSON
/// `{"text": "...", "tooltip": "...", "icon": "..."}`. Empty output hides
/// the module.
pub fn parse(stdout: &str, default_icon: Option<&'static str>) -> Option<Output> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(obj) = val.as_object()
    {
        let text = obj
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if text.is_empty() {
            return None;
        }
        let tooltip = obj
            .get("tooltip")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        let icon = obj
            .get("icon")
            .and_then(serde_json::Value::as_str)
            .and_then(crate::modes::icon)
            .or(default_icon);
        let level = match obj
            .get("class")
            .or_else(|| obj.get("state"))
            .and_then(serde_json::Value::as_str)
        {
            Some("critical") => Level::Critical,
            Some("warning") => Level::Warning,
            _ => Level::Normal,
        };
        return Some(Output {
            text: text.to_owned(),
            tooltip,
            icon,
            level,
        });
    }
    let line = trimmed.lines().next()?.trim();
    if line.is_empty() {
        return None;
    }
    Some(Output {
        text: line.to_owned(),
        tooltip: String::new(),
        icon: default_icon,
        level: Level::Normal,
    })
}

/// Runs `command` until `stop` and calls `on_line` for each stdout line.
/// `pid` is set so the caller can kill the process while a read is blocked.
pub fn follow(
    command: &str,
    stop: &std::sync::atomic::AtomicBool,
    pid: &std::sync::atomic::AtomicU32,
    mut on_line: impl FnMut(String),
) {
    use std::io::{BufRead, BufReader};
    use std::sync::atomic::Ordering;
    let Ok(mut child) = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    pid.store(child.id(), Ordering::Relaxed);
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(line) = line else { break };
            on_line(line);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    pid.store(0, Ordering::Relaxed);
}

/// Runs a shell command once and returns stdout on exit status 0.
pub fn run_once(command: &str) -> Option<String> {
    if command.trim().is_empty() {
        return None;
    }
    let out = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Renders a script module for the bar.
pub fn view(name: &str, out: &Output, has_click: bool, has_right: bool, has_scroll: bool, pad: Edges) -> El<Msg> {
    let ink = match out.level {
        Level::Critical => Ink::Error,
        Level::Warning => Ink::Primary,
        Level::Normal => Ink::OnSurface,
    };
    let mut parts = Vec::new();
    if let Some(icon) = out.icon {
        parts.push(El::icon(icon).ink(ink));
    }
    parts.push(El::text(&out.text, Type::Body).ink(ink));
    let on_press = has_click.then(|| Msg::ScriptClick(name.to_owned()));
    let mut el = El::press(6.0, parts, on_press)
        .padding(pad)
        .key(("script", name.to_owned()));
    if has_right {
        el = el.on_secondary(Msg::ScriptRightClick(name.to_owned()));
    }
    if has_scroll {
        let name = name.to_owned();
        el = el.on_scroll(move |steps| Msg::ScriptScroll(name.clone(), steps));
    }
    if !out.tooltip.is_empty() {
        el = el.tooltip(&out.tooltip);
    }
    el
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_json_script_outputs() {
        assert_eq!(parse("   \n ", None), None);
        assert_eq!(
            parse(" 22C \nextra line", Some("sun")),
            Some(Output {
                text: "22C".into(),
                tooltip: String::new(),
                icon: Some("sun"),
                level: Level::Normal,
            })
        );
        assert_eq!(
            parse(
                r#"{"text": "42%", "tooltip": "CPU load", "icon": "bolt", "class": "warning"}"#,
                Some("sun")
            ),
            Some(Output {
                text: "42%".into(),
                tooltip: "CPU load".into(),
                icon: Some("bolt"),
                level: Level::Warning,
            })
        );
        assert_eq!(parse(r#"{"text": ""}"#, None), None);
    }
}
