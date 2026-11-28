//! Files for the launcher to find: all under a folder, listed once on a
//! thread of their own, then found by name as they are typed. What is
//! hidden, and folders of build output and of other people's code, are
//! left out; so is all past a limit, as a home can hold millions.

use std::path::{Path, PathBuf};

use crate::search::fit;

/// At most this many listed.
const MOST: usize = 200_000;
/// Found, at most this many shown.
const SHOWN: usize = 50;

/// Folders not looked into.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "node_modules" | "__pycache__") || name.starts_with("result")
}

/// Every file and folder under `root`, but for what is skipped, to the
/// limit; folders first found first.
pub fn list(root: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut todo = std::collections::VecDeque::from([root.to_owned()]);
    while let Some(dir) = todo.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            // Links are not followed: no loops, no other disks.
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_dir && !skipped(&name) {
                todo.push_back(path.clone());
            }
            all.push(path);
            if all.len() >= MOST {
                return all;
            }
        }
    }
    all
}

/// The ones of `all` whose names `query` fits, best first: by how well,
/// then the nearer the root, then by name.
pub fn found<'a>(all: &'a [PathBuf], query: &str) -> Vec<&'a Path> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(&Path, u8, usize)> = all
        .iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            let level = fit(&name, &query);
            (level >= 2).then(|| (path.as_path(), level, path.components().count()))
        })
        .collect();
    hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)).then(a.0.cmp(b.0)));
    hits.truncate(SHOWN);
    hits.into_iter().map(|(path, ..)| path).collect()
}

/// Where the launcher looks for files: the folder set, `~` its home, or
/// the home.
pub fn root(set: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    match set.trim() {
        "" => home,
        "~" => home,
        set => match set.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(set),
        },
    }
}

/// `path` as it is said: under the home, from `~`.
pub fn said(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.as_deref().and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_listed_but_for_the_hidden_and_build_output_and_found_by_name() {
        let root = std::env::temp_dir().join(format!("yokoso-files-{}", std::process::id()));
        for path in [
            "notes/plan.md",
            "notes/deep/plan-old.md",
            "code/app/target/debug/plan.md",
            ".hidden/plan.md",
            "code/app/src/main.rs",
            "Planning.ods",
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let all = list(&root);
        let names = |found: Vec<&Path>| -> Vec<String> {
            found
                .iter()
                .map(|path| path.strip_prefix(&root).unwrap().display().to_string())
                .collect()
        };
        assert_eq!(
            names(found(&all, "plan")),
            ["Planning.ods", "notes/plan.md", "notes/deep/plan-old.md"]
        );
        assert_eq!(names(found(&all, "main")), ["code/app/src/main.rs"]);
        // A word inside a name; nothing for nothing typed.
        assert_eq!(names(found(&all, "old")), ["notes/deep/plan-old.md"]);
        assert!(found(&all, " ").is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_root_is_the_home_where_none_is_set() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(root(""), home);
        assert_eq!(root("~/Documents"), home.join("Documents"));
        assert_eq!(root("/srv"), PathBuf::from("/srv"));
        assert_eq!(said(&home.join("a/b")), "~/a/b");
    }
}
