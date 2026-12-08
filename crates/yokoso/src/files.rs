//! Path expansion helper and fast asynchronous file search for the launcher's
//! `/files` mode (`fd` when installed, with a bounded breadth-first Rust walk
//! fallback).

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use crate::search::fit;

/// Maximum results returned for one file search.
pub const MAX_RESULTS: usize = 80;
/// Debounce delay between consecutive keystrokes in `/files`.
pub const SETTLE: Duration = Duration::from_millis(120);
/// Fallback walker bounds so huge trees never stall.
const WALK_DEPTH: usize = 6;
const WALK_LIMIT: usize = 20_000;
const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "target", ".cache", "__pycache__"];

/// Expands `~` or empty string to `$HOME`.
pub fn root(set: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    match set.trim() {
        "" | "~" => home,
        set => match set.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(set),
        },
    }
}

/// One matched file or directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub name: String,
    pub parent: String,
    pub is_dir: bool,
}

/// Result of a background file search request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub number: u64,
    pub query: String,
    pub hits: Vec<Hit>,
}

/// Coordinates cancellable background file searches (one active request at a time).
#[derive(Default)]
pub struct Searcher {
    latest: Arc<AtomicU64>,
    running: Arc<Mutex<Option<u32>>>,
}

impl Searcher {
    /// Creates a new search request, cancelling any earlier in-flight search.
    pub fn ask(&self, query: &str, wait: Duration) -> Ask {
        let number = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        self.kill_running();
        Ask {
            number,
            query: query.to_owned(),
            root: root(""),
            wait,
            latest: self.latest.clone(),
            running: self.running.clone(),
        }
    }

    /// Cancels any active search request.
    pub fn stop(&self) {
        self.latest.fetch_add(1, Ordering::SeqCst);
        self.kill_running();
    }

    fn kill_running(&self) {
        if let Ok(mut guard) = self.running.lock()
            && let Some(pid) = guard.take()
        {
            kill_pid(pid);
        }
    }
}

/// One queued file search to execute on a worker thread.
pub struct Ask {
    number: u64,
    query: String,
    root: PathBuf,
    wait: Duration,
    latest: Arc<AtomicU64>,
    running: Arc<Mutex<Option<u32>>>,
}

impl Ask {
    pub fn number(&self) -> u64 {
        self.number
    }

    fn cancelled(&self) -> bool {
        self.latest.load(Ordering::SeqCst) != self.number
    }

    /// Runs the search, returning `None` if superseded before completion.
    pub fn run(self) -> Option<Found> {
        if !self.wait.is_zero() {
            let step = Duration::from_millis(20);
            let mut left = self.wait;
            while !left.is_zero() {
                if self.cancelled() {
                    return None;
                }
                let nap = left.min(step);
                std::thread::sleep(nap);
                left = left.saturating_sub(nap);
            }
        }
        if self.cancelled() {
            return None;
        }
        let hits = search_in(&self.root, &self.query, MAX_RESULTS, &self.running, || self.cancelled());
        if self.cancelled() {
            return None;
        }
        Some(Found {
            number: self.number,
            query: self.query,
            hits,
        })
    }
}

fn kill_pid(pid: u32) {
    let Ok(raw) = i32::try_from(pid) else {
        return;
    };
    if let Some(p) = rustix::process::Pid::from_raw(raw) {
        let _ = rustix::process::kill_process(p, rustix::process::Signal::TERM);
    }
}

/// Formats `path`'s parent directory concisely using `~` when inside `home`.
fn format_parent(path: &Path, home: &Path) -> String {
    let Some(parent) = path.parent() else {
        return String::new();
    };
    if parent == home {
        return "~".into();
    }
    if let Ok(rel) = parent.strip_prefix(home) {
        return format!("~/{}", rel.display());
    }
    parent.display().to_string()
}

fn make_hit(path: PathBuf, is_dir: bool, home: &Path) -> Option<Hit> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let parent = format_parent(&path, home);
    Some(Hit {
        path,
        name,
        parent,
        is_dir,
    })
}

/// Searches `dir` for entries matching `query`. Uses `fd` when available for
/// speed and `.gitignore` awareness, falling back to a bounded pure-Rust BFS walk.
fn search_in(
    dir: &Path,
    query: &str,
    max: usize,
    running: &Mutex<Option<u32>>,
    cancelled: impl Fn() -> bool,
) -> Vec<Hit> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return list_top(dir, max);
    }
    if let Some(hits) = search_fd(dir, trimmed, max, running, &cancelled) {
        return rank_hits(hits, trimmed, max);
    }
    if cancelled() {
        return Vec::new();
    }
    let hits = search_walk(dir, trimmed, max * 3, &cancelled);
    rank_hits(hits, trimmed, max)
}

/// Lists non-hidden top-level entries in `dir`, directories first.
fn list_top(dir: &Path, max: usize) -> Vec<Hit> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut hits: Vec<Hit> = entries
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            make_hit(e.path(), is_dir, dir)
        })
        .collect();
    hits.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    hits.truncate(max);
    hits
}

/// Runs `fd` if present in `PATH`. Returns `None` if `fd` is not installed.
fn search_fd(
    dir: &Path,
    query: &str,
    max: usize,
    running: &Mutex<Option<u32>>,
    cancelled: &impl Fn() -> bool,
) -> Option<Vec<Hit>> {
    let mut cmd = Command::new("fd");
    cmd.args([
        "--color=never",
        "--fixed-strings",
        "--ignore-case",
        "--max-depth",
        "7",
        "--max-results",
    ])
    .arg((max * 2).to_string())
    .arg("--")
    .arg(query)
    .arg(dir)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return None,
    };
    let pid = child.id();
    if let Ok(mut guard) = running.lock() {
        *guard = Some(pid);
    }

    let mut hits = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if cancelled() {
                let _ = child.kill();
                break;
            }
            let raw = line.trim();
            if raw.is_empty() {
                continue;
            }
            let path = PathBuf::from(raw);
            let is_dir = path.is_dir();
            if let Some(hit) = make_hit(path, is_dir, dir) {
                hits.push(hit);
            }
        }
    }
    let _ = child.wait();
    if let Ok(mut guard) = running.lock()
        && *guard == Some(pid)
    {
        *guard = None;
    }
    Some(hits)
}

/// Pure-Rust bounded breadth-first fallback when `fd` is unavailable.
fn search_walk(dir: &Path, query: &str, cap: usize, cancelled: &impl Fn() -> bool) -> Vec<Hit> {
    let lowered = query.to_lowercase();
    let show_hidden = lowered.starts_with('.');
    let mut queue = VecDeque::new();
    queue.push_back((dir.to_path_buf(), 0usize));
    let mut hits = Vec::new();
    let mut visited = 0usize;

    while let Some((current, depth)) = queue.pop_front() {
        if cancelled() || visited >= WALK_LIMIT || hits.len() >= cap {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if cancelled() || visited >= WALK_LIMIT || hits.len() >= cap {
                break;
            }
            visited += 1;
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let is_dir = ft.is_dir();
            let path = entry.path();
            if fit(&name.to_lowercase(), &lowered) > 0
                && let Some(hit) = make_hit(path.clone(), is_dir, dir)
            {
                hits.push(hit);
            }
            if is_dir && !ft.is_symlink() && depth < WALK_DEPTH && !SKIP_DIRS.contains(&name.as_ref()) {
                queue.push_back((path, depth + 1));
            }
        }
    }
    hits
}

/// Ranks matched files: best filename score first, then shallower paths, then alphabetically.
fn rank_hits(mut hits: Vec<Hit>, query: &str, max: usize) -> Vec<Hit> {
    let lowered = query.to_lowercase();
    hits.sort_by(|a, b| {
        let sa = fit(&a.name.to_lowercase(), &lowered);
        let sb = fit(&b.name.to_lowercase(), &lowered);
        let da = a.path.components().count();
        let db = b.path.components().count();
        sb.cmp(&sa)
            .then_with(|| da.cmp(&db))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    hits.truncate(max);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_is_the_home_where_none_is_set() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(root(""), home);
        assert_eq!(root("~/Documents"), home.join("Documents"));
        assert_eq!(root("/srv"), PathBuf::from("/srv"));
    }

    #[test]
    fn search_walk_finds_nested_files_and_skips_ignored_dirs() {
        let dir = std::env::temp_dir().join(format!("yokoso-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::write(dir.join("notes/roadmap.md"), "plan").unwrap();
        std::fs::write(dir.join("notes/draft.txt"), "text").unwrap();
        std::fs::write(dir.join(".git/roadmap.md"), "hidden").unwrap();
        std::fs::write(dir.join("node_modules/pkg/roadmap.md"), "ignored").unwrap();

        let top = list_top(&dir, MAX_RESULTS);
        assert_eq!(top.len(), 2, "only non-hidden top-level entries: {top:?}");
        assert!(top[0].is_dir);

        let hits = rank_hits(
            search_walk(&dir, "roadmap", MAX_RESULTS, &|| false),
            "roadmap",
            MAX_RESULTS,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "roadmap.md");
        assert_eq!(hits[0].parent, "~/notes");
        assert!(!hits[0].is_dir);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
