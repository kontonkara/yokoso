//! Environment diagnostics: `yokoso doctor [--json]`.
//! Inspects configuration, compositor IPC, niri rules include, DRM/Mesa setup
//! (purely via sysfs so discrete GPUs are never woken), system/session D-Bus
//! services, PAM/polkit helpers, and optional external tools.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Serialize;
use zbus::fdo::DBusProxy;

use crate::{config, ipc, shot};

const POLKIT_SOCKET: &str = "/run/polkit/agent-helper.socket";
const POLKIT_HELPERS: &[&str] = &[
    "/run/wrappers/bin/polkit-agent-helper-1",
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
];
const MESA_ICDS: &[&str] = &[
    "/run/opengl-driver/share/glvnd/egl_vendor.d/50_mesa.json",
    "/usr/share/glvnd/egl_vendor.d/50_mesa.json",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Error,
}

impl Status {
    fn tag(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Warn => "warn",
            Status::Error => "err",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    pub ok: bool,
    pub checks: Vec<Check>,
}

/// Discovers `/dev/dri/renderD*` nodes and their kernel driver names via sysfs
/// without opening any DRM device (never wakes a suspended discrete GPU).
pub fn drm_render_nodes() -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut nodes: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.starts_with("renderD") {
                return None;
            }
            let driver_link = entry.path().join("device/driver");
            let driver = fs::read_link(&driver_link)
                .ok()
                .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "unknown".into());
            Some((format!("/dev/dri/{name}"), driver))
        })
        .collect();
    nodes.sort_by(|a, b| a.0.cmp(&b.0));
    nodes
}

/// Picks the preferred integrated/Mesa VAAPI render node from `(device, driver)` pairs,
/// skipping discrete NVIDIA/nouveau drivers so hybrid laptops stay suspended.
pub fn preferred_igpu_node(nodes: &[(String, String)]) -> Option<String> {
    const IGPU_DRIVERS: &[&str] = &[
        "amdgpu", "i915", "xe", "radeon", "vc4", "v3d", "panfrost", "panthor", "msm",
    ];
    if let Some((dev, _)) = nodes.iter().find(|(_, driver)| IGPU_DRIVERS.contains(&driver.as_str())) {
        return Some(dev.clone());
    }
    nodes
        .iter()
        .find(|(_, driver)| !matches!(driver.as_str(), "nvidia" | "nouveau"))
        .map(|(dev, _)| dev.clone())
}

fn check_config() -> (Check, config::Config) {
    let dir = config::dir();
    match config::load(&dir) {
        Ok(cfg) => (
            Check {
                name: "config",
                status: Status::Ok,
                detail: format!("valid ({})", dir.display()),
            },
            cfg,
        ),
        Err(error) => (
            Check {
                name: "config",
                status: Status::Error,
                detail: error,
            },
            config::Config::default(),
        ),
    }
}

fn check_shell() -> Check {
    match ipc::ask("yokoso", &["ping".into()]) {
        Ok(_) => Check {
            name: "shell",
            status: Status::Ok,
            detail: "running and answering on IPC socket".into(),
        },
        Err(_) => Check {
            name: "shell",
            status: Status::Warn,
            detail: "no running yokoso shell detected on current WAYLAND_DISPLAY".into(),
        },
    }
}

fn check_niri() -> Check {
    let Some(path) = std::env::var_os("NIRI_SOCKET").filter(|v| !v.is_empty()) else {
        return Check {
            name: "niri",
            status: Status::Warn,
            detail: "NIRI_SOCKET is not set".into(),
        };
    };
    let reply = UnixStream::connect(&path).and_then(|mut stream| {
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        writeln!(stream, "\"Version\"")?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(line)
    });
    match reply {
        Ok(line) => {
            let version = serde_json::from_str::<serde_json::Value>(&line)
                .ok()
                .and_then(|v| v["Ok"]["Version"].as_str().map(str::to_owned));
            Check {
                name: "niri",
                status: Status::Ok,
                detail: match version {
                    Some(ver) => format!("connected ({ver})"),
                    None => "connected".into(),
                },
            }
        }
        Err(error) => Check {
            name: "niri",
            status: Status::Warn,
            detail: format!("cannot talk to NIRI_SOCKET: {error}"),
        },
    }
}

fn niri_config_includes_rules(config_text: &str) -> bool {
    config_text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.starts_with("//") && trimmed.contains("include") && trimmed.contains("yokoso/niri.kdl")
    })
}

fn check_niri_rules() -> Check {
    let rules = crate::notes::Store::path().with_file_name("niri.kdl");
    let rules_exists = rules.is_file();
    let niri_cfg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("niri/config.kdl"));

    let included = niri_cfg
        .as_deref()
        .and_then(|p| fs::read_to_string(p).ok())
        .is_some_and(|text| niri_config_includes_rules(&text));

    match (rules_exists, included) {
        (true, true) => Check {
            name: "niri-rules",
            status: Status::Ok,
            detail: format!("{} present and included by niri config", rules.display()),
        },
        (true, false) => Check {
            name: "niri-rules",
            status: Status::Warn,
            detail: format!(
                "{} exists, but niri/config.kdl does not appear to include it (add: include optional=true \"~/.local/state/yokoso/niri.kdl\")",
                rules.display()
            ),
        },
        (false, true) => Check {
            name: "niri-rules",
            status: Status::Ok,
            detail: "niri config includes yokoso/niri.kdl (will be created when yokoso starts)".into(),
        },
        (false, false) => Check {
            name: "niri-rules",
            status: Status::Warn,
            detail: "niri.kdl not generated yet and not found in niri/config.kdl".into(),
        },
    }
}

fn check_gpu() -> Check {
    let nodes = drm_render_nodes();
    let mesa_icd = MESA_ICDS.iter().find(|p| Path::new(p).is_file()).copied();
    let summary: Vec<String> = nodes.iter().map(|(d, drv)| format!("{d} ({drv})")).collect();
    match (preferred_igpu_node(&nodes), mesa_icd) {
        (Some(igpu), Some(_)) => Check {
            name: "gpu",
            status: Status::Ok,
            detail: format!("Mesa ICD found; preferred iGPU {igpu}; nodes: {}", summary.join(", ")),
        },
        (Some(igpu), None) => Check {
            name: "gpu",
            status: Status::Warn,
            detail: format!(
                "preferred iGPU {igpu} (nodes: {}), but standard 50_mesa.json ICD not found",
                summary.join(", ")
            ),
        },
        (None, _) if nodes.is_empty() => Check {
            name: "gpu",
            status: Status::Warn,
            detail: "no /sys/class/drm/renderD* nodes detected".into(),
        },
        (None, _) => Check {
            name: "gpu",
            status: Status::Warn,
            detail: format!("no integrated GPU node detected (nodes: {})", summary.join(", ")),
        },
    }
}

fn check_pipewire() -> Check {
    let socket = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pipewire-0"));
    let has_socket = socket.as_deref().is_some_and(Path::exists);
    let has_wpctl = shot::installed("wpctl");
    match (has_socket, has_wpctl) {
        (true, true) => Check {
            name: "pipewire",
            status: Status::Ok,
            detail: "pipewire-0 socket present and wpctl installed".into(),
        },
        (true, false) => Check {
            name: "pipewire",
            status: Status::Warn,
            detail: "pipewire-0 socket present, but wpctl not found in PATH (audio controls need WirePlumber)".into(),
        },
        (false, _) => Check {
            name: "pipewire",
            status: Status::Warn,
            detail: "pipewire-0 socket not found in XDG_RUNTIME_DIR".into(),
        },
    }
}

fn check_dbus_system() -> Check {
    let result = zbus::block_on(async {
        let bus = zbus::connection::Builder::system()
            .method_timeout(Duration::from_secs(2))
            .build()
            .await?;
        let dbus = DBusProxy::new(&bus).await?;
        let names = dbus.list_names().await?;
        let has = |target: &str| names.iter().any(|n| n.as_str() == target);
        let services = [
            ("NetworkManager", has("org.freedesktop.NetworkManager")),
            ("BlueZ", has("org.bluez")),
            ("UPower", has("org.freedesktop.UPower")),
            ("logind", has("org.freedesktop.login1")),
            ("PolicyKit1", has("org.freedesktop.PolicyKit1")),
            (
                "PowerProfiles",
                has("org.freedesktop.UPower.PowerProfiles") || has("net.hadess.PowerProfiles"),
            ),
        ];
        Ok::<_, zbus::Error>(services)
    });
    match result {
        Ok(services) => {
            let up: Vec<&str> = services.iter().filter(|(_, ok)| *ok).map(|(n, _)| *n).collect();
            let missing: Vec<&str> = services.iter().filter(|(_, ok)| !*ok).map(|(n, _)| *n).collect();
            if missing.is_empty() {
                Check {
                    name: "dbus-system",
                    status: Status::Ok,
                    detail: format!("all services active ({})", up.join(", ")),
                }
            } else {
                Check {
                    name: "dbus-system",
                    status: Status::Warn,
                    detail: format!("active: {}; missing: {}", up.join(", "), missing.join(", ")),
                }
            }
        }
        Err(error) => Check {
            name: "dbus-system",
            status: Status::Error,
            detail: format!("cannot connect to system D-Bus: {error}"),
        },
    }
}

fn check_polkit(cfg: &config::Config) -> Check {
    if !cfg.polkit.enabled {
        return Check {
            name: "polkit",
            status: Status::Ok,
            detail: "disabled in config (polkit.enabled = false)".into(),
        };
    }
    if Path::new(POLKIT_SOCKET).exists() {
        return Check {
            name: "polkit",
            status: Status::Ok,
            detail: format!("socket-activated helper available ({POLKIT_SOCKET})"),
        };
    }
    let custom = cfg.polkit.helper.trim();
    if !custom.is_empty() && Path::new(custom).is_file() {
        return Check {
            name: "polkit",
            status: Status::Ok,
            detail: format!("configured helper found ({custom})"),
        };
    }
    if let Some(found) = POLKIT_HELPERS.iter().find(|p| Path::new(p).is_file()) {
        return Check {
            name: "polkit",
            status: Status::Ok,
            detail: format!("helper found ({found})"),
        };
    }
    Check {
        name: "polkit",
        status: Status::Warn,
        detail: "neither /run/polkit/agent-helper.socket nor polkit-agent-helper-1 found".into(),
    }
}

fn check_pam(cfg: &config::Config) -> Check {
    let service = cfg.lock.pam_service.trim();
    let configured = Path::new("/etc/pam.d").join(service);
    if !service.is_empty() && configured.is_file() {
        return Check {
            name: "pam",
            status: Status::Ok,
            detail: format!("service file found ({})", configured.display()),
        };
    }
    let fallback = Path::new("/etc/pam.d/login");
    if fallback.is_file() {
        return Check {
            name: "pam",
            status: Status::Warn,
            detail: format!(
                "{} not found; lock screen will fall back to {}",
                configured.display(),
                fallback.display()
            ),
        };
    }
    Check {
        name: "pam",
        status: Status::Error,
        detail: "no PAM service file found under /etc/pam.d".into(),
    }
}

fn check_recorder(cfg: &config::Config) -> Check {
    let custom = cfg.shot.recorder.trim();
    let found: Vec<&str> = ["gpu-screen-recorder", "wf-recorder", "wl-screenrec"]
        .into_iter()
        .filter(|tool| shot::installed(tool))
        .collect();
    let slurp = shot::installed("slurp");
    if !custom.is_empty() {
        return Check {
            name: "recorder",
            status: Status::Ok,
            detail: format!("custom shot.recorder configured; detected: {}", found.join(", ")),
        };
    }
    if found.is_empty() {
        Check {
            name: "recorder",
            status: Status::Warn,
            detail: "no recorder in PATH (install gpu-screen-recorder, wf-recorder, or wl-screenrec)".into(),
        }
    } else {
        let area = if slurp {
            "slurp available for area selection"
        } else {
            "slurp not installed (area recording unavailable)"
        };
        Check {
            name: "recorder",
            status: Status::Ok,
            detail: format!("found: {}; {area}", found.join(", ")),
        }
    }
}

fn check_helpers() -> Check {
    let tools = [
        ("pw-play", "UI sounds"),
        ("wtype", "clipboard direct paste"),
        ("ddcutil", "external monitor brightness"),
        ("bootctl", "greeter boot entries"),
    ];
    let present: Vec<&str> = tools
        .iter()
        .filter(|(bin, _)| shot::installed(bin))
        .map(|(bin, _)| *bin)
        .collect();
    let missing: Vec<String> = tools
        .iter()
        .filter(|(bin, _)| !shot::installed(bin))
        .map(|(bin, why)| format!("{bin} ({why})"))
        .collect();
    if missing.is_empty() {
        Check {
            name: "helpers",
            status: Status::Ok,
            detail: format!("all optional helpers installed ({})", present.join(", ")),
        }
    } else {
        let installed = if present.is_empty() {
            "none".into()
        } else {
            present.join(", ")
        };
        Check {
            name: "helpers",
            status: Status::Ok,
            detail: format!("installed: {installed}; optional missing: {}", missing.join(", ")),
        }
    }
}

pub fn collect() -> Report {
    let (cfg_check, cfg) = check_config();
    let checks = vec![
        cfg_check,
        check_shell(),
        check_niri(),
        check_niri_rules(),
        check_gpu(),
        check_pipewire(),
        check_dbus_system(),
        check_polkit(&cfg),
        check_pam(&cfg),
        check_recorder(&cfg),
        check_helpers(),
    ];
    let ok = !checks.iter().any(|c| c.status == Status::Error);
    Report { ok, checks }
}

pub fn format_text(report: &Report) -> String {
    let mut out = String::new();
    for check in &report.checks {
        out.push_str(&format!(
            "[{:4}] {:<12} {}\n",
            check.status.tag(),
            check.name,
            check.detail
        ));
    }
    let errs = report.checks.iter().filter(|c| c.status == Status::Error).count();
    let warns = report.checks.iter().filter(|c| c.status == Status::Warn).count();
    out.push_str(&format!(
        "\nSummary: {} checks, {} errors, {} warnings\n",
        report.checks.len(),
        errs,
        warns
    ));
    out
}

pub fn run(args: &[String]) -> Result<bool, String> {
    let json = match args {
        [] => false,
        [flag] if flag == "--json" => true,
        [other, ..] => return Err(format!("doctor: unknown option {other}")),
    };
    let report = collect();
    if json {
        let text = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        println!("{text}");
    } else {
        print!("{}", format_text(&report));
    }
    Ok(report.ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_integrated_gpu_and_skips_nvidia() {
        let nodes = vec![
            ("/dev/dri/renderD128".into(), "nvidia".into()),
            ("/dev/dri/renderD129".into(), "amdgpu".into()),
        ];
        assert_eq!(preferred_igpu_node(&nodes).as_deref(), Some("/dev/dri/renderD129"));

        let only_nv = vec![("/dev/dri/renderD128".into(), "nvidia".into())];
        assert_eq!(preferred_igpu_node(&only_nv), None);
    }

    #[test]
    fn detects_uncommented_niri_rules_include() {
        let commented = "// include optional=true \"~/.local/state/yokoso/niri.kdl\"\n";
        assert!(!niri_config_includes_rules(commented));

        let active = "include optional=true \"~/.local/state/yokoso/niri.kdl\"\n";
        assert!(niri_config_includes_rules(active));
    }

    #[test]
    fn formats_summary_counts() {
        let report = Report {
            ok: false,
            checks: vec![
                Check {
                    name: "config",
                    status: Status::Ok,
                    detail: "valid".into(),
                },
                Check {
                    name: "niri",
                    status: Status::Warn,
                    detail: "missing".into(),
                },
                Check {
                    name: "pam",
                    status: Status::Error,
                    detail: "missing".into(),
                },
            ],
        };
        let text = format_text(&report);
        assert!(text.contains("[ok  ] config"));
        assert!(text.contains("[warn] niri"));
        assert!(text.contains("[err ] pam"));
        assert!(text.contains("3 checks, 1 errors, 1 warnings"));
    }
}
