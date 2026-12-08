//! Tailscale status reader and quick toggle (`tailscale status --json`,
//! `tailscale up` / `tailscale down`), polled only when `bar.network.tailscale`
//! is enabled.

use std::process::{Command, Stdio};

use serde_json::Value;

/// Tailscale backend state reported by `tailscale status --json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    Running,
    #[default]
    Stopped,
    NeedsLogin,
    Starting,
    Other(String),
}

impl Backend {
    fn parse(word: &str) -> Self {
        match word {
            "Running" => Self::Running,
            "Stopped" => Self::Stopped,
            "NeedsLogin" | "NeedsMachineAuth" => Self::NeedsLogin,
            "Starting" => Self::Starting,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

/// Snapshot of local Tailscale status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub available: bool,
    pub backend: Backend,
    pub hostname: String,
    pub ip: String,
    pub tailnet: String,
    pub exit_node: Option<String>,
    pub peers_online: usize,
}

impl Status {
    /// Short description shown under the Tailscale row in Control Center.
    pub fn summary(&self) -> String {
        match &self.backend {
            Backend::Running => {
                let mut parts = Vec::new();
                if !self.ip.is_empty() {
                    parts.push(self.ip.clone());
                } else if !self.tailnet.is_empty() {
                    parts.push(self.tailnet.clone());
                }
                if let Some(exit) = &self.exit_node {
                    parts.push(format!("exit: {exit}"));
                } else if self.peers_online > 0 {
                    let noun = if self.peers_online == 1 { "peer" } else { "peers" };
                    parts.push(format!("{} {noun}", self.peers_online));
                }
                if parts.is_empty() {
                    "Connected".into()
                } else {
                    parts.join(" \u{b7} ")
                }
            }
            Backend::Stopped => "Disconnected".into(),
            Backend::NeedsLogin => "Needs login".into(),
            Backend::Starting => "Starting\u{2026}".into(),
            Backend::Other(state) => state.clone(),
        }
    }

    /// Concise suffix appended to the bar network tooltip while Tailscale is up.
    pub fn tooltip_note(&self) -> Option<String> {
        if !self.available || !self.backend.is_running() {
            return None;
        }
        if let Some(exit) = &self.exit_node {
            Some(format!("Tailscale (exit: {exit})"))
        } else if !self.ip.is_empty() {
            Some(format!("Tailscale ({})", self.ip))
        } else {
            Some("Tailscale".into())
        }
    }
}

/// Parses JSON output from `tailscale status --json`.
pub fn parse_status(raw: &str) -> Option<Status> {
    let json: Value = serde_json::from_str(raw).ok()?;
    let backend = Backend::parse(json.get("BackendState")?.as_str()?);
    let self_node = json.get("Self");
    let hostname = self_node
        .and_then(|s| s.get("HostName"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ip = self_node
        .and_then(|s| s.get("TailscaleIPs"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find_map(Value::as_str))
        .unwrap_or("")
        .to_owned();
    let tailnet = json
        .get("CurrentTailnet")
        .and_then(|t| t.get("Name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let exit_id = json
        .get("ExitNodeStatus")
        .and_then(|e| e.get("ID"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());

    let mut peers_online = 0usize;
    let mut exit_node = None;
    if let Some(peers) = json.get("Peer").and_then(Value::as_object) {
        for peer in peers.values() {
            if peer.get("Online").and_then(Value::as_bool).unwrap_or(false) {
                peers_online += 1;
            }
            if let Some(target_id) = exit_id
                && peer.get("ID").and_then(Value::as_str) == Some(target_id)
            {
                let name = peer
                    .get("HostName")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| peer.get("DNSName").and_then(Value::as_str))
                    .unwrap_or("exit");
                exit_node = Some(name.trim_end_matches('.').to_owned());
            }
        }
    }
    if exit_id.is_some() && exit_node.is_none() {
        exit_node = Some("active".into());
    }

    Some(Status {
        available: true,
        backend,
        hostname,
        ip,
        tailnet,
        exit_node,
        peers_online,
    })
}

/// Queries current Tailscale status via `tailscale status --json`.
pub fn query() -> Status {
    let Ok(out) = Command::new("tailscale")
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .output()
    else {
        return Status::default();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    parse_status(&text).unwrap_or_default()
}

/// Runs `tailscale up` or `tailscale down` and returns updated status.
pub fn toggle(up: bool) -> Status {
    let sub = if up { "up" } else { "down" };
    let _ = Command::new("tailscale")
        .arg(sub)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    query()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_running_tailscale_with_peers_and_exit_node() {
        let sample = r#"{
            "BackendState": "Running",
            "Self": {
                "HostName": "alpha",
                "TailscaleIPs": ["100.64.10.2", "fd7a:115c::2"]
            },
            "CurrentTailnet": { "Name": "example.ts.net" },
            "ExitNodeStatus": { "ID": "nEXIT", "Online": true },
            "Peer": {
                "k1": { "ID": "nEXIT", "HostName": "hel-exit", "Online": true },
                "k2": { "ID": "n2", "HostName": "phone", "Online": true },
                "k3": { "ID": "n3", "HostName": "nas", "Online": false }
            }
        }"#;
        let status = parse_status(sample).unwrap();
        assert!(status.available);
        assert!(status.backend.is_running());
        assert_eq!(status.ip, "100.64.10.2");
        assert_eq!(status.peers_online, 2);
        assert_eq!(status.exit_node.as_deref(), Some("hel-exit"));
        assert_eq!(status.summary(), "100.64.10.2 \u{b7} exit: hel-exit");
        assert_eq!(status.tooltip_note().as_deref(), Some("Tailscale (exit: hel-exit)"));
    }

    #[test]
    fn parses_stopped_tailscale_without_tooltip() {
        let sample = r#"{"BackendState": "Stopped", "Self": {"HostName": "alpha"}}"#;
        let status = parse_status(sample).unwrap();
        assert!(status.available);
        assert!(!status.backend.is_running());
        assert_eq!(status.summary(), "Disconnected");
        assert_eq!(status.tooltip_note(), None);
    }
}
