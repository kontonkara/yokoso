//! yokoso: a desktop shell for Wayland.

// The dump is one large `json!`, and the macro takes a step for each token of it.
#![recursion_limit = "512"]

mod apps;
mod backlight;
mod bar;
mod bluez;
mod calc;
mod clip;
mod config;
mod currency;
mod demo;
mod doctor;
mod face;
mod files;
mod fprint;
mod greetd;
mod greeter;
mod icon_theme;
mod ics;
mod idle;
mod ipc;
mod keys;
mod lang;
mod launch;
mod lock;
mod logind;
mod modes;
mod mpris;
mod night;
mod niri;
mod nm;
mod nm_wifi;
mod notes;
mod notify;
mod palette;
mod pam;
mod panel;
mod polkit;
mod power_actions;
mod ppd;
mod probe;
mod probe_clipboard;
mod pw;
mod qr;
mod rfkill;
mod search;
mod settings;
mod sfx;
mod shot;
mod sni;
mod tailscale;
mod units;
mod upower;
mod wallpaper;
mod weather;

use std::process::ExitCode;

const USAGE: &str = "usage: yokoso [shell [--window]]
       yokoso probe [--window|--lock] [--idle SECONDS]  (a test card on every output, or in a window; --lock, a test tool and no lock screen: the card on the session locked, Escape unlocks; --idle SECONDS, idle timers said as they go off)
       yokoso probe [--clipboard]      (the same card, and the clipboard watched and logged)
       yokoso demo [--layer]           (every element, in a window or as a layer)
       yokoso settings [page|key]      (the settings window: look, bar, wallpaper, launcher, control, notifications, osd, clipboard, screenshots, lock, session, greeter, about; or at a setting, as bar.height)
       yokoso validate [file]          (the config and its overrides, or one file)
       yokoso doctor [--json]          (checks config, compositor, GPU, D-Bus services, polkit, PAM, and helpers)
       yokoso apps [query]             (the applications there are to launch, or those a query finds, best first)
       yokoso launch <id[/action]> [typed]   (starts one in a scope of its own, as the launcher would)
       yokoso launcher [toggle|open|close] [text]   (the launcher: shown, with text typed, or put away)
       yokoso control [toggle|open|close] [page]   (the control center: shown, at wifi, bluetooth, sound, power or night, or put away)
       yokoso shot area|screen|window [seconds]   (a screenshot by niri, saved in the folder set; after seconds)
       yokoso shot record|stop|folder   (the screen recorded till stopped; the folder opened)
       yokoso dmenu [-p prompt] [--password] [--index] [--only-match] [--select line]   (lines on stdin chosen from in the launcher)
       yokoso notify [-u low|normal|critical] [-a app] [-i icon] [-t ms] [--transient] <summary> [body]   (sends a desktop notification directly through yokoso)
       yokoso greeter                  (the login screen, run by greetd: see dist/README.md)
       yokoso lock                     (locks the session until the password is given; one already locking is left to it)
       yokoso session [toggle|open|close]   (the session menu: lock, log out, suspend, restart, power off)
       yokoso msg [--settings|--greeter|--lock] <command> [args…]   (ping, stats, dump, reload, overlay [on|off], move [seconds], idle <seconds|off>)";

fn main() -> ExitCode {
    // First, before any thread: it changes the environment.
    yokoso_ui::gpu::prefer_mesa();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("YOKOSO_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        None | Some("shell") => shell(args.iter().any(|arg| arg == "--window")),
        Some("probe") => probe(
            args.iter().any(|arg| arg == "--window"),
            args.iter().any(|arg| arg == "--lock"),
            args.iter().any(|arg| arg == "--clipboard"),
            &args,
        ),
        Some("demo") => demo(args.iter().any(|arg| arg == "--layer")),
        Some("msg") if args.get(1).is_some_and(|arg| arg == "--settings") && args.len() > 2 => {
            ipc::send(settings::SOCKET, &args[2..])
        }
        Some("msg") if args.get(1).is_some_and(|arg| arg == "--greeter") && args.len() > 2 => {
            ipc::send(greeter::SOCKET, &args[2..])
        }
        Some("msg") if args.get(1).is_some_and(|arg| arg == "--lock") && args.len() > 2 => {
            ipc::send(lock::SOCKET, &args[2..])
        }
        Some("msg") if args.len() > 1 => ipc::send("yokoso", &args[1..]),
        Some("lock") => lock(),
        Some("settings") => settings(args.get(1)),
        Some("greeter") => greeter(),
        Some("validate") => validate(args.get(1)),
        Some("doctor") => match doctor::run(&args[1..]) {
            Ok(true) => Ok(()),
            Ok(false) => return ExitCode::from(1),
            Err(error) => Err(error),
        },
        Some("apps") => {
            apps(args.get(1));
            Ok(())
        }
        Some("launch") if args.len() > 1 => launch(&args[1], args.get(2)),
        Some("launcher" | "control" | "session" | "shot") => ipc::send("yokoso", &args),
        Some("notify") => notify_cli(&args[1..]),
        Some("dmenu") => match dmenu(&args[1..]) {
            Ok(true) => Ok(()),
            Ok(false) => return ExitCode::from(1),
            Err(error) => Err(error),
        },
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(_) => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yokoso: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The applications there are to launch, one a line: id, name, command.
/// With `query`, those it finds, best first, as the launcher has them.
fn apps(query: Option<&String>) {
    use std::io::Write;
    let mut apps = apps::Apps::default();
    let apps = apps.now();
    let mut out = std::io::stdout().lock();
    let cfg = config::load(&config::dir()).unwrap_or_default();
    let lines: Vec<String> = match query {
        None => apps
            .iter()
            .map(|app| format!("{}\t{}\t{}", app.id, app.name, app.exec.join(" ")))
            .collect(),
        Some(query) => search::search(
            apps,
            query,
            &search::Launches::load(),
            &cfg.launcher.pinned,
            &cfg.launcher.hidden,
            now(),
        )
        .into_iter()
        .map(|hit| match hit {
            search::Hit::App(at) => format!("{}\t{}", apps[at].id, apps[at].name),
            search::Hit::Action(at, number) => {
                let (app, action) = (&apps[at], &apps[at].actions[number]);
                format!("{}/{}\t{} — {}", app.id, action.id, app.name, action.name)
            }
        })
        .collect(),
    };
    for line in lines {
        // Read by something that stopped reading, as head: done.
        if writeln!(out, "{line}").is_err() {
            return;
        }
    }
}

/// Lines on stdin to choose from in the launcher; the one chosen on stdout.
/// Nothing chosen, or no shell to ask: 1.
fn dmenu(args: &[String]) -> Result<bool, String> {
    use std::io::{BufRead, Read};
    let mut options = serde_json::Map::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "-p" | "--prompt" => {
                options.insert("prompt".into(), words.next().cloned().unwrap_or_default().into());
            }
            "--password" => {
                options.insert("password".into(), true.into());
            }
            "--index" => {
                options.insert("index".into(), true.into());
            }
            "--only-match" => {
                options.insert("only_match".into(), true.into());
            }
            "--select" => {
                options.insert("select".into(), words.next().cloned().unwrap_or_default().into());
            }
            prompt if !prompt.starts_with('-') => {
                options.insert("prompt".into(), prompt.into());
            }
            other => return Err(format!("dmenu: no option {other}")),
        }
    }
    let mut input = String::new();
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        std::io::stdin()
            .read_to_string(&mut input)
            .map_err(|error| error.to_string())?;
    }
    let lines: Vec<String> = input
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    // The answer comes to a socket of its own, once chosen.
    let reply = ipc::path("yokoso")?.with_file_name(format!("yokoso-dmenu-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&reply);
    let listener =
        std::os::unix::net::UnixListener::bind(&reply).map_err(|error| format!("{}: {error}", reply.display()))?;
    listener.set_nonblocking(true).map_err(|error| error.to_string())?;
    let cleanup = || {
        let _ = std::fs::remove_file(&reply);
    };
    let mut ask = vec![
        "launcher".to_owned(),
        "dmenu".to_owned(),
        reply.to_string_lossy().into_owned(),
        serde_json::Value::Object(options).to_string(),
    ];
    ask.extend(lines);
    if let Err(error) = ipc::ask("yokoso", &ask) {
        cleanup();
        return Err(error.unwrap_or_else(|| "no yokoso is running".into()));
    }
    let mut since_ping = std::time::Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let mut line = String::new();
                let _ = std::io::BufReader::new(stream).read_line(&mut line);
                cleanup();
                let answer: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                return Ok(match answer.get("answer").and_then(serde_json::Value::as_str) {
                    Some(text) => {
                        println!("{text}");
                        true
                    }
                    None => false,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                // The shell gone while waiting: no answer will come.
                if since_ping.elapsed() > std::time::Duration::from_secs(1) {
                    since_ping = std::time::Instant::now();
                    if matches!(ipc::ask("yokoso", &["ping".to_owned()]), Err(None)) {
                        cleanup();
                        return Ok(false);
                    }
                }
            }
            Err(error) => {
                cleanup();
                return Err(error.to_string());
            }
        }
    }
}

/// Seconds since the epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Starts the application `which` (`id`, or `id/action`) as the launcher
/// would, `typed` the words it was found by, and keeps that it was.
fn launch(which: &str, typed: Option<&String>) -> Result<(), String> {
    let mut apps = apps::Apps::default();
    let apps = apps.now();
    let (id, action) = match which.split_once('/') {
        Some((id, action)) => (id, Some(action)),
        None => (which, None),
    };
    let app = apps
        .iter()
        .find(|app| app.id == id)
        .ok_or_else(|| format!("no application {id}"))?;
    let action = match action {
        Some(action) => Some(
            app.actions
                .iter()
                .position(|known| known.id == action)
                .ok_or_else(|| format!("{id} has no action {action}"))?,
        ),
        None => None,
    };
    let terminal = launch::terminal(
        &config::load(&config::dir()).unwrap_or_default().launcher.terminal,
        apps,
    );
    launch::start(app, action, &terminal, None)?;
    let mut launches = search::Launches::load();
    launches.launched(&app.id, typed.map_or("", String::as_str), now());
    launches.save();
    Ok(())
}

/// The demo of every element.
fn demo(layer: bool) -> Result<(), String> {
    let mut socket = None;
    let done = yokoso_ui::app::run(demo::Demo::new(layer), |app| {
        socket = Some(ipc::listen(&app.ui, "yokoso")?);
        Ok(())
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    done
}

/// Checks `file`, or the config and its overrides where they are.
fn validate(file: Option<&String>) -> Result<(), String> {
    let files: Vec<std::path::PathBuf> = match file {
        Some(file) => vec![file.into()],
        None => config::FILES
            .iter()
            .map(|name| config::dir().join(name))
            .filter(|path| path.exists())
            .collect(),
    };
    for path in &files {
        config::validate(path)?;
        println!("{}: ok", path.display());
    }
    if files.is_empty() {
        println!("no config in {}: the defaults are in force", config::dir().display());
    }
    Ok(())
}

/// The shell: the bar on the main screen, or in a window to try it.
fn shell(window: bool) -> Result<(), String> {
    let dir = config::dir();
    let config = config::load(&dir).unwrap_or_else(|error| {
        tracing::warn!(%error, "config not read: the defaults are in force");
        config::Config::default()
    });
    let theme = config.theme();
    let exported = palette::export(&theme);
    if exported && !config.look.on_palette_change.is_empty() {
        palette::run_hook(&config.look.on_palette_change, &theme);
    }
    let borders = config.look.sync_niri_colors.then(|| palette::border_colors(&theme));
    let _ = niri::write_rules(
        settings::APP_ID,
        config.look.real_blur,
        config.bar_blur_radius(),
        config.panel_blur_radius(),
        borders.as_ref(),
    );
    let mut socket = None;
    let done = yokoso_ui::app::run(bar::Bar::new(window, config), |app| {
        socket = Some(ipc::listen(&app.ui, "yokoso")?);
        bar::Bar::start(&mut app.ui, &mut app.shell);
        let sender = app.ui.sender();
        config::watch(dir, move |loaded| {
            let _ = sender.send(bar::Message::Config(Box::new(loaded)));
        })?;
        Ok(())
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    done
}

/// The probe of stage 0: a card on every output, or in a window; with
/// `lock`, on the session locked, to test the lock.
/// With `clipboard`, it watches the clipboard too.
fn probe(window: bool, lock: bool, clipboard: bool, args: &[String]) -> Result<(), String> {
    let dir = config::dir();
    let config = config::load(&dir).unwrap_or_else(|error| {
        tracing::warn!(%error, "config not read: the defaults are in force");
        config::Config::default()
    });
    let mut socket = None;
    let denied = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut probe = probe::Probe::new(window, config);
    if lock {
        probe = probe.locking(denied.clone());
    }
    let done = yokoso_ui::app::run(probe, |app| {
        socket = Some(ipc::listen(&app.ui, "yokoso")?);
        if lock {
            app.ui.lock()?;
        }
        if clipboard {
            app.shell.watch_clipboard(&mut app.ui);
        }
        app.shell.start(&mut app.ui, args)?;
        let sender = app.ui.sender();
        config::watch(dir, move |loaded| {
            let _ = sender.send(probe::Message::Config(loaded));
        })?;
        Ok(())
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    if denied.get() {
        return Err("the compositor would not lock the session: something else holds it locked".into());
    }
    done
}

/// The pages' words, as the usage and a wrong one have them listed.
fn pages() -> String {
    settings::Page::ALL
        .iter()
        .map(|page| page.word())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The settings window, at `page`; one already open turns to it and is
/// raised instead.
fn settings(page: Option<&String>) -> Result<(), String> {
    // A key, as `bar.height`: its page, and it gone to there.
    let key = page.filter(|word| word.contains('.')).cloned();
    let page = match &key {
        Some(key) => {
            let found = settings::all(config::dir())
                .into_iter()
                .find(|setting| setting.key == *key);
            let found = found.ok_or_else(|| format!("no setting {key}"))?;
            settings::Page::named(found.page)
        }
        None => page
            .map(|word| settings::Page::named(word).ok_or_else(|| format!("no page {word}: {}", pages())))
            .transpose()?,
    };
    let show: Vec<String> = std::iter::once("show".to_owned())
        .chain(page.map(|page| page.word().to_owned()))
        .chain(key.clone())
        .collect();
    match ipc::ask(settings::SOCKET, &show) {
        Ok(_) => return Ok(()),
        Err(Some(error)) => return Err(error),
        Err(None) => {}
    }
    let dir = config::dir();
    let cfg = config::load(&dir).unwrap_or_default();
    let borders = cfg.look.sync_niri_colors.then(|| palette::border_colors(&cfg.theme()));
    // Written just now, niri may take them in only after the window opens.
    if niri::write_rules(
        settings::APP_ID,
        cfg.look.real_blur,
        cfg.bar_blur_radius(),
        cfg.panel_blur_radius(),
        borders.as_ref(),
    ) {
        niri::float_own(settings::APP_ID);
    }
    let mut socket = None;
    let mut window = settings::Settings::new(dir.clone(), page);
    if let Some(key) = &key {
        window.goto(key);
    }
    let done = yokoso_ui::app::run(window, |app| {
        socket = Some(ipc::listen(&app.ui, settings::SOCKET)?);
        let sender = app.ui.sender();
        config::watch(dir, move |_| {
            let _ = sender.send(());
        })?;
        Ok(())
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    done
}

/// The greeter: the login screen, for greetd to run in a compositor of its
/// own.
fn greeter() -> Result<(), String> {
    let config = config::load(&config::dir()).unwrap_or_else(|error| {
        tracing::warn!(%error, "config not read: the defaults are in force");
        config::Config::default()
    });
    let mut socket = None;
    let done = yokoso_ui::app::run(greeter::Greeter::new(&config), |app| {
        socket = Some(ipc::listen(&app.ui, greeter::SOCKET)?);
        greeter::Greeter::start(&mut app.ui, &mut app.shell);
        Ok(())
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    done
}

/// The lock screen: locks the session, shows on every output, and ends
/// once PAM has taken the password. One already locking is left to it.
/// Refused by the compositor, or the lock taken away: an error. However
/// it ends but by the password, the session stays as the compositor has
/// it: locked, if it was.
fn lock() -> Result<(), String> {
    // Only a lock screen that answers is one: anything else at that socket
    // is a lock not made, which an error says plainly.
    if let Ok(answer) = ipc::ask(lock::SOCKET, &["ping".to_owned()])
        && answer.as_str() == Some("pong")
    {
        tracing::info!("a lock screen is there already");
        return Ok(());
    }
    let config = config::load(&config::dir()).unwrap_or_else(|error| {
        tracing::warn!(%error, "config not read: the defaults are in force");
        config::Config::default()
    });
    let end = std::rc::Rc::new(std::cell::Cell::new(lock::End::default()));
    let mut socket = None;
    let done = yokoso_ui::app::run(lock::Lock::new(config, end.clone()), |app| {
        socket = Some(ipc::listen(&app.ui, lock::SOCKET)?);
        lock::Lock::start(&mut app.ui, &mut app.shell)
    });
    if let Some(path) = socket {
        let _ = std::fs::remove_file(path);
    }
    done?;
    match end.get() {
        lock::End::Unlocked => Ok(()),
        lock::End::Denied => {
            Err("the compositor would not lock the session: another locker holds it, or it has no way to".into())
        }
        lock::End::Lost => Err("the compositor took the lock away".into()),
        lock::End::Other => {
            Err("the lock screen ended without unlocking: the session stays as the compositor has it".into())
        }
    }
}

/// Sends a notification directly to the running yokoso shell over IPC.
fn notify_cli(args: &[String]) -> Result<(), String> {
    let mut req = notify::CliNotify::default();
    let mut pos = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-u" | "--urgency" => {
                i += 1;
                let value = args.get(i).ok_or("missing value after --urgency")?;
                req.urgency = match value.to_ascii_lowercase().as_str() {
                    "low" => notify::Urgency::Low,
                    "normal" => notify::Urgency::Normal,
                    "critical" => notify::Urgency::Critical,
                    other => return Err(format!("unknown urgency {other:?}: low, normal, or critical")),
                };
            }
            "-a" | "--app-name" => {
                i += 1;
                req.app = args.get(i).ok_or("missing value after --app-name")?.clone();
            }
            "-i" | "--icon" => {
                i += 1;
                req.icon = args.get(i).ok_or("missing value after --icon")?.clone();
            }
            "-t" | "--expire-time" => {
                i += 1;
                let raw = args.get(i).ok_or("missing value after --expire-time")?;
                let ms = raw
                    .parse::<i32>()
                    .map_err(|_| format!("invalid timeout {raw:?}: want milliseconds"))?;
                req.timeout_ms = Some(ms);
            }
            "--transient" => {
                req.transient = true;
            }
            "--" => {
                pos.extend(args[i + 1..].iter().cloned());
                break;
            }
            flag if flag.starts_with('-') => {
                return Err(format!(
                    "unknown flag {flag:?}: usage: yokoso notify [-u low|normal|critical] [-a app] [-i icon] [-t ms] [--transient] <summary> [body]"
                ));
            }
            word => pos.push(word.to_owned()),
        }
        i += 1;
    }
    if pos.is_empty() {
        return Err(
            "usage: yokoso notify [-u low|normal|critical] [-a app] [-i icon] [-t ms] [--transient] <summary> [body]"
                .into(),
        );
    }
    req.summary = pos[0].clone();
    if pos.len() > 1 {
        req.body = pos[1..].join(" ");
    }
    let payload = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    ipc::send("yokoso", &["notify".to_owned(), payload])
}
