//! Modes of the launcher made of scripts: one command lists a mode's rows,
//! a line each, and another is run with the row used. A list is made by
//! `sh -c` on a thread of its own, one at a time: asking for another stops
//! the one before, so a slow one or one that never ends holds nothing up.

use std::{
    io::{BufRead, BufReader, Read},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use crate::{apps::App, config::Custom, launch, search::fit};

/// Rows shown, at most.
pub const MOST: usize = 200;
/// Lines kept of a list that what is typed finds among, at most; and bytes
/// read of any list.
pub const KEPT: usize = 10_000;
const BYTES: u64 = 4 << 20;
/// A live list is asked for anew this long after the last key.
pub const SETTLE: Duration = Duration::from_millis(200);

/// The words the launcher's own modes are typed and named by: taken.
pub const TAKEN: [&str; 15] = [
    "apps",
    "win",
    "windows",
    "calc",
    "emoji",
    "file",
    "files",
    "set",
    "settings",
    "shot",
    "capture",
    "clip",
    "clipboard",
    "wall",
    "wallpaper",
];
/// A name's letters, at most, and as many modes: their tabs, shown by
/// their icons but for the one chosen, fit beside the launcher's own.
const NAME_MOST: usize = 16;
const MODES_MOST: usize = 5;

/// One of the shell's own icons, by its name.
pub fn icon(name: &str) -> Option<&'static str> {
    yokoso_ui::icons::names().find(|known| *known == name)
}

/// Whether `name` may name a mode: small letters, digits, `-` and `_`, not
/// too many, and none of the launcher's own words.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("a mode of the launcher has no name".into());
    }
    let plain = name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_');
    if !plain {
        return Err(format!(
            "{name:?} can't name a mode of the launcher: small letters, digits, - and _ only"
        ));
    }
    if name.len() > NAME_MOST {
        return Err(format!(
            "{name:?} is too long a name for a mode of the launcher: {NAME_MOST} letters at most"
        ));
    }
    if TAKEN.contains(&name) {
        return Err(format!("{name:?} is a mode the launcher has already"));
    }
    Ok(())
}

/// Whether `modes` may all be: each well named, no name twice, each with
/// something to list, its icon one there is.
pub fn check(modes: &[Custom]) -> Result<(), String> {
    if modes.len() > MODES_MOST {
        return Err(format!("{} modes of the launcher, {MODES_MOST} at most", modes.len()));
    }
    for (at, mode) in modes.iter().enumerate() {
        check_name(&mode.name)?;
        if modes[..at].iter().any(|other| other.name == mode.name) {
            return Err(format!("two modes of the launcher are named {:?}", mode.name));
        }
        if mode.list.trim().is_empty() {
            return Err(format!(
                "the launcher's mode {:?} lists nothing: its `list` is empty",
                mode.name
            ));
        }
        if !mode.icon.is_empty() && icon(&mode.icon).is_none() {
            return Err(format!(
                "the launcher's mode {:?}: no icon named {:?}",
                mode.name, mode.icon
            ));
        }
    }
    Ok(())
}

/// One row a list gave: what it shows, the words under it, and what using
/// it gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub sub: String,
    pub value: String,
}

/// A line as a list prints it, `text<TAB>subtext<TAB>value`: the last two
/// where there are any, its value its text where it has none, and all
/// past the second tab its value. One that shows nothing is no row.
pub fn line(printed: &str) -> Option<Line> {
    let mut parts = printed.trim_end_matches(['\r', '\n']).splitn(3, '\t');
    let text = parts.next()?.trim();
    if text.is_empty() {
        return None;
    }
    let sub = parts.next().unwrap_or("").trim();
    let value = parts.next().filter(|value| !value.is_empty()).unwrap_or(text);
    Some(Line {
        text: text.to_owned(),
        sub: sub.to_owned(),
        value: value.to_owned(),
    })
}

/// The ones of `all` that `typed` finds, by their text or the words under
/// it, the better fits first, else as listed; all of them for nothing
/// typed. No more than are shown.
pub fn found(all: &[Line], typed: &str) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return (0..all.len().min(MOST)).collect();
    }
    let mut hits: Vec<(usize, u8)> = all
        .iter()
        .enumerate()
        .filter_map(|(at, line)| {
            let level = fit(&line.text.to_lowercase(), &typed).max(fit(&line.sub.to_lowercase(), &typed));
            (level > 0).then_some((at, level))
        })
        .collect();
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.1));
    hits.truncate(MOST);
    hits.into_iter().map(|(at, _)| at).collect()
}

/// Where the commands run: the home, where there is one.
fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|home| home.is_dir())
}

/// A row of `mode` used: its command run with the row's `value` as its
/// `$1` and what is `typed` as its `$2`, apart from the shell as an
/// application is, and never waited on.
pub fn run(mode: &Custom, value: &str, typed: &str) {
    let app = App {
        id: format!("mode-{}", mode.name),
        exec: ["sh", "-c", &mode.run, "sh", value, typed].map(str::to_owned).to_vec(),
        path: home(),
        ..App::default()
    };
    if let Err(error) = launch::start(&app, None, &[], None) {
        tracing::warn!(%error, mode = %mode.name, "its command did not start");
    }
}

/// A lock taken whatever became of the thread that held it last.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Stops the process `pid` and all it started that stayed in its group.
fn stop_group(pid: u32) {
    if let Some(pid) = i32::try_from(pid).ok().and_then(rustix::process::Pid::from_raw) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

/// What asks the lists, one at a time: the last asked is the one answered.
#[derive(Default)]
pub struct Lister {
    /// The number of the last asked: a list of a lower number is old, and
    /// never answers.
    last: Arc<AtomicU64>,
    /// The process listing now, at the head of a group of its own, while it
    /// is not yet waited on: its number is its own till then, so stopping
    /// it stops nothing else.
    running: Arc<Mutex<Option<u32>>>,
}

impl Lister {
    /// A list to make for the mode `name`: `command` with `typed` as its
    /// `$1`, started after `wait`, no more than `keep` of its lines read.
    /// What was asked before is stopped and never answers.
    pub fn ask(&self, name: &str, command: &str, typed: &str, wait: Duration, keep: usize) -> Ask {
        Ask {
            number: self.stop(),
            name: name.to_owned(),
            command: command.to_owned(),
            typed: typed.to_owned(),
            wait,
            keep,
            last: self.last.clone(),
            running: self.running.clone(),
        }
    }

    /// Stops the list being made, if one is: nothing asked so far answers.
    /// The number of what is asked next.
    pub fn stop(&self) -> u64 {
        let next = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(pid) = locked(&self.running).take() {
            stop_group(pid);
        }
        next
    }
}

/// A list asked for: made by `run`, on a thread of its own.
pub struct Ask {
    number: u64,
    name: String,
    command: String,
    typed: String,
    wait: Duration,
    keep: usize,
    last: Arc<AtomicU64>,
    running: Arc<Mutex<Option<u32>>>,
}

/// A list made: which asking it answers, and its lines.
#[derive(Debug, PartialEq)]
pub struct Listed {
    pub number: u64,
    pub lines: Vec<Line>,
}

impl Ask {
    pub fn number(&self) -> u64 {
        self.number
    }

    /// What it is asked with, after how long, and how many lines it keeps.
    #[cfg(test)]
    pub fn asked(&self) -> (&str, Duration, usize) {
        (&self.typed, self.wait, self.keep)
    }

    /// Whether another was asked since, or all were stopped.
    fn old(&self) -> bool {
        self.last.load(Ordering::SeqCst) != self.number
    }

    /// Makes the list, waiting on it: its lines, none where it failed; or
    /// nothing at all, once it is old.
    pub fn run(self) -> Option<Listed> {
        if !self.wait.is_zero() {
            std::thread::sleep(self.wait);
        }
        if self.old() {
            return None;
        }
        let mut command = Command::new("sh");
        command
            .args(["-c", &self.command, "sh", &self.typed])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            // What it complains of goes where the shell's own log does.
            .stderr(Stdio::inherit())
            // A group of its own: stopped, what it started goes with it.
            .process_group(0);
        if let Some(home) = home() {
            command.current_dir(home);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!(%error, mode = %self.name, "its list did not start");
                return Some(Listed {
                    number: self.number,
                    lines: Vec::new(),
                });
            }
        };
        let pid = child.id();
        {
            let mut running = locked(&self.running);
            // Asked anew while this one started: it was not there to stop.
            if self.old() {
                drop(running);
                stop_group(pid);
                let _ = child.wait();
                return None;
            }
            *running = Some(pid);
        }
        let mut lines = Vec::new();
        let mut enough = false;
        if let Some(out) = child.stdout.take() {
            let mut out = BufReader::new(out.take(BYTES));
            let mut printed = Vec::new();
            while !enough {
                printed.clear();
                match out.read_until(b'\n', &mut printed) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => lines.extend(line(&String::from_utf8_lossy(&printed))),
                }
                enough = lines.len() >= self.keep;
            }
            enough |= out.get_ref().limit() == 0;
        }
        {
            // Not waited on yet, so the number is still its own.
            let mut running = locked(&self.running);
            if *running == Some(pid) {
                *running = None;
            }
            // With more to say than is read, it would never end by itself.
            if enough {
                stop_group(pid);
            }
        }
        let ended = child.wait();
        if self.old() {
            return None;
        }
        match ended {
            Ok(status) if status.success() || enough => {}
            Ok(status) => tracing::warn!(mode = %self.name, %status, "its list failed"),
            Err(error) => tracing::warn!(mode = %self.name, %error, "its list was not waited on"),
        }
        Some(Listed {
            number: self.number,
            lines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(name: &str) -> Custom {
        Custom {
            name: name.into(),
            list: "true".into(),
            ..Custom::default()
        }
    }

    #[test]
    fn a_name_is_small_letters_digits_dashes_and_none_of_the_launchers_own() {
        for name in ["todo", "my-notes", "ps_2", "0", "window"] {
            assert_eq!(check_name(name), Ok(()), "{name}");
        }
        for name in ["", "Todo", "my notes", "a/b", "/todo", "caf\u{e9}", "a.b"] {
            assert!(check_name(name).is_err(), "{name:?} passed");
        }
        assert!(check_name("abcdefghijklmnop").is_ok());
        assert!(check_name("abcdefghijklmnopq").unwrap_err().contains("too long"));
        for name in TAKEN {
            assert!(check_name(name).unwrap_err().contains("already"), "{name}");
        }
    }

    #[test]
    fn modes_are_checked_each_and_together() {
        assert_eq!(check(&[]), Ok(()));
        assert_eq!(check(&[mode("todo"), mode("notes")]), Ok(()));
        assert!(check(&[mode("todo"), mode("todo")]).unwrap_err().contains("two modes"));
        assert!(check(&[mode("calc")]).unwrap_err().contains("already"));
        let nothing = Custom {
            list: "  ".into(),
            ..mode("todo")
        };
        assert!(check(&[nothing]).unwrap_err().contains("lists nothing"));
        let icon = |icon: &str| Custom {
            icon: icon.into(),
            ..mode("todo")
        };
        assert_eq!(check(&[icon("play")]), Ok(()));
        assert!(check(&[icon("zyxw-no-icon")]).unwrap_err().contains("no icon"));
        let many: Vec<Custom> = (0..6).map(|at| mode(&format!("mode-{at}"))).collect();
        assert_eq!(check(&many[..5]), Ok(()));
        assert!(check(&many).unwrap_err().contains("5 at most"));
    }

    fn row(text: &str, sub: &str, value: &str) -> Line {
        Line {
            text: text.into(),
            sub: sub.into(),
            value: value.into(),
        }
    }

    #[test]
    fn a_line_is_its_text_the_words_under_it_and_its_value() {
        assert_eq!(line("Buy milk\ttoday\t17\n"), Some(row("Buy milk", "today", "17")));
        // The last two where there are any: the value is the text then.
        assert_eq!(line("Buy milk\ttoday"), Some(row("Buy milk", "today", "Buy milk")));
        assert_eq!(line("Buy milk"), Some(row("Buy milk", "", "Buy milk")));
        assert_eq!(line("Buy milk\t\t"), Some(row("Buy milk", "", "Buy milk")));
        assert_eq!(line("Buy milk\t\t17"), Some(row("Buy milk", "", "17")));
        // What shows is trimmed; a value is kept as it is, its tabs too.
        assert_eq!(
            line("  Buy milk \t today \t a\tb \r\n"),
            Some(row("Buy milk", "today", " a\tb "))
        );
        // Nothing to show is no row.
        assert_eq!(line(""), None);
        assert_eq!(line("  \n"), None);
        assert_eq!(line("\tunder\tvalue"), None);
    }

    #[test]
    fn what_is_typed_finds_among_the_lines_the_better_fits_first() {
        let all = [
            row("Water the plants", "home", "1"),
            row("Plan the week", "work", "2"),
            row("Call home", "", "3"),
            row("plan", "", "4"),
        ];
        assert_eq!(found(&all, ""), [0, 1, 2, 3]);
        assert_eq!(found(&all, "  "), [0, 1, 2, 3]);
        // The whole of it, its start, the start of a word.
        assert_eq!(found(&all, "Plan"), [3, 1, 0]);
        // By the words under it too.
        assert_eq!(found(&all, "home"), [0, 2]);
        assert_eq!(found(&all, "zyxw"), [0usize; 0]);
        // No more than are shown.
        let many: Vec<Line> = (0..MOST + 50).map(|at| row(&format!("line {at}"), "", "")).collect();
        assert_eq!(found(&many, "").len(), MOST);
        assert_eq!(found(&many, "line").len(), MOST);
    }

    #[test]
    fn a_list_is_made_by_its_command_with_what_is_typed() {
        let lister = Lister::default();
        let ask = lister.ask(
            "test",
            "printf 'one\\tunder\\tvalue\\n\\ntwo\\n'; echo \"typed: $1\"",
            "some words",
            Duration::ZERO,
            KEPT,
        );
        let number = ask.number();
        assert_eq!(
            ask.run(),
            Some(Listed {
                number,
                lines: vec![
                    row("one", "under", "value"),
                    row("two", "", "two"),
                    row("typed: some words", "", "typed: some words"),
                ],
            })
        );
        // One that fails lists what it printed, if anything: nothing here.
        let listed = lister.ask("test", "exit 3", "", Duration::ZERO, KEPT).run();
        assert_eq!(listed.map(|listed| listed.lines), Some(Vec::new()));
    }

    #[test]
    fn a_list_with_no_end_is_read_as_far_as_kept_and_stopped() {
        let lister = Lister::default();
        let started = std::time::Instant::now();
        let listed = lister.ask("test", "yes line", "", Duration::ZERO, 3).run().unwrap();
        assert_eq!(listed.lines.len(), 3);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(*locked(&lister.running), None);
    }

    #[test]
    fn a_list_asked_anew_stops_the_one_before_which_never_answers() {
        let lister = Lister::default();
        let started = std::time::Instant::now();
        let slow = lister.ask("test", "sleep 30; echo late", "", Duration::ZERO, KEPT);
        let slow = std::thread::spawn(move || slow.run());
        // Once it runs.
        let mut pid = None;
        while pid.is_none() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
            pid = *locked(&lister.running);
        }
        let pid = pid.expect("the slow list runs");
        let quick = lister.ask("test", "echo now", "", Duration::ZERO, KEPT).run().unwrap();
        assert_eq!(quick.lines, [row("now", "", "now")]);
        assert_eq!(slow.join().unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(5), "the slow one was waited on");
        // And its group is gone (a killed grandchild may take a moment for init to reap).
        let group = rustix::process::Pid::from_raw(pid as i32).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while rustix::process::test_kill_process_group(group).is_ok() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(rustix::process::test_kill_process_group(group).is_err());
    }

    #[test]
    fn a_list_asked_anew_while_it_waits_never_starts() {
        let lister = Lister::default();
        let mark = std::env::temp_dir().join(format!("yokoso-modes-{}-waited", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let first = lister.ask(
            "test",
            &format!("touch '{}'", mark.display()),
            "",
            Duration::from_millis(100),
            KEPT,
        );
        let first = std::thread::spawn(move || first.run());
        let second = lister.ask("test", "echo second", "", Duration::ZERO, KEPT);
        assert_eq!(first.join().unwrap(), None);
        assert!(!mark.exists(), "the first one ran");
        // Stopped, none answers.
        lister.stop();
        assert_eq!(second.run(), None);
    }
}
