//! Starting an application: in a systemd scope of its own, named as
//! systemd's spec for desktop applications has it, so it lives and ends
//! apart from the shell; with the activation token for its window, where
//! there is one; in a terminal where its entry asks for one.

use crate::apps::App;

/// A unit name part as systemd escapes it: what is not a letter, a digit,
/// `:`, `_` or `.` as `\xNN`, a dash too, since dashes part the name.
fn escape(part: &str) -> String {
    let mut out = String::new();
    for (at, byte) in part.bytes().enumerate() {
        let keep = byte.is_ascii_alphanumeric() || byte == b':' || byte == b'_' || (byte == b'.' && at > 0);
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("\\x{byte:02x}"));
        }
    }
    out
}

/// The scope an application of id `id` runs in: `app-yokoso-<id>-<random>`.
pub fn unit(id: &str, random: u32) -> String {
    format!("app-yokoso-{}-{random:08x}.scope", escape(id))
}

/// Whether `program` is in `PATH`.
fn found(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// What runs a program in a terminal: the one set (`kitty -e`, split at
/// spaces), else `xdg-terminal-exec`, else the first terminal among
/// `apps` with `-e`.
pub fn terminal(set: &str, apps: &[App]) -> Vec<String> {
    terminal_with(set, apps, found)
}

fn terminal_with(set: &str, apps: &[App], found: impl Fn(&str) -> bool) -> Vec<String> {
    let set: Vec<String> = set.split_whitespace().map(str::to_owned).collect();
    if !set.is_empty() {
        return set;
    }
    if found("xdg-terminal-exec") {
        return vec!["xdg-terminal-exec".into()];
    }
    apps.iter()
        .find(|app| app.categories.iter().any(|category| category == "TerminalEmulator"))
        .map(|app| {
            let mut command = app.exec.clone();
            command.push("-e".into());
            command
        })
        .unwrap_or_else(|| vec!["xterm".into(), "-e".into()])
}

/// The words to run `app` (or its action number `action`) by, in its
/// terminal where it asks for one.
pub fn command(app: &App, action: Option<usize>, terminal: &[String]) -> Vec<String> {
    let exec = action
        .and_then(|number| app.actions.get(number))
        .map_or(&app.exec, |action| &action.exec);
    if app.terminal {
        terminal.iter().chain(exec).cloned().collect()
    } else {
        exec.clone()
    }
}

/// Starts `app` (or its action number `action`) in a scope of its own,
/// `token` given to its window; never waits on it.
pub fn start(app: &App, action: Option<usize>, terminal: &[String], token: Option<&str>) -> Result<(), String> {
    let words = command(app, action, terminal);
    let (program, args) = words.split_first().ok_or("nothing to run")?;
    let random = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos() ^ std::process::id().rotate_left(16));
    // A scope where the user's systemd is there to make one; else as is.
    let systemd = std::env::var_os("XDG_RUNTIME_DIR")
        .is_some_and(|run| std::path::Path::new(&run).join("systemd/private").exists());
    let mut run = if systemd && found("systemd-run") {
        let mut run = std::process::Command::new("systemd-run");
        run.args([
            "--user",
            "--scope",
            "--quiet",
            "--collect",
            "--slice=app-graphical.slice",
        ])
        .arg(format!("--unit={}", unit(&app.id, random)))
        .arg("--")
        .arg(program)
        .args(args);
        run
    } else {
        let mut run = std::process::Command::new(program);
        run.args(args);
        run
    };
    if let Some(dir) = app.path.as_ref().filter(|dir| dir.is_dir()) {
        run.current_dir(dir);
    }
    match token {
        Some(token) => run.env("XDG_ACTIVATION_TOKEN", token).env("DESKTOP_STARTUP_ID", token),
        // Never one the shell was itself started with: a token is for one
        // window, once.
        None => run.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID"),
    };
    // What the shell set for its own drawing stays with it.
    for name in yokoso_ui::gpu::own_env() {
        run.env_remove(name);
    }
    run.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = run.spawn().map_err(|error| format!("{program}: {error}"))?;
    // Reaped when it ends: the scope's process is this child.
    let _ = std::thread::Builder::new()
        .name("reaper".into())
        .spawn(move || child.wait());
    tracing::info!(app = %app.id, ?action, "started");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_scope_is_named_as_systemd_names_apps() {
        assert_eq!(
            unit("org.gnome.Nautilus", 0xab),
            "app-yokoso-org.gnome.Nautilus-000000ab.scope"
        );
        assert_eq!(unit("kde-dolphin", 1), "app-yokoso-kde\\x2ddolphin-00000001.scope");
        assert_eq!(unit("a b", 1), "app-yokoso-a\\x20b-00000001.scope");
    }

    #[test]
    fn a_terminal_app_runs_in_the_terminal_set() {
        let htop = App {
            id: "htop".into(),
            exec: vec!["htop".into()],
            terminal: true,
            ..App::default()
        };
        let kitty = terminal("kitty -e", &[]);
        assert_eq!(command(&htop, None, &kitty), ["kitty", "-e", "htop"]);
        let gui = App {
            exec: vec!["firefox".into()],
            ..App::default()
        };
        assert_eq!(command(&gui, None, &kitty), ["firefox"]);
    }

    #[test]
    fn with_none_set_the_first_terminal_app_is_taken() {
        // Without xdg-terminal-exec.
        let foot = App {
            exec: vec!["foot".into()],
            categories: vec!["System".into(), "TerminalEmulator".into()],
            ..App::default()
        };
        assert_eq!(terminal_with("", &[App::default(), foot], |_| false), ["foot", "-e"]);
        assert_eq!(
            terminal_with("", &[], |program| program == "xdg-terminal-exec"),
            ["xdg-terminal-exec"]
        );
    }
}
