//! The applications there are to launch, as the freedesktop desktop entry
//! spec has them: `applications/` in the user's data home, then in each of
//! `XDG_DATA_DIRS`, the first file of an id the one that counts. Names in
//! the user's language, the plain ones kept to search by too; what is not
//! to show (hidden, no display, not for this desktop, its program not
//! there) left out. Read again only once a directory changed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// An application, as its desktop entry has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// Its desktop file id: `org.gnome.Nautilus` for
    /// `applications/org.gnome.Nautilus.desktop`.
    pub id: String,
    /// In the user's language, where the entry has it.
    pub name: String,
    /// The name as written without a language, when it differs.
    pub plain_name: Option<String>,
    pub generic: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    pub icon: Option<String>,
    /// The program and its arguments, field codes gone.
    pub exec: Vec<String>,
    /// Where it starts.
    pub path: Option<PathBuf>,
    pub terminal: bool,
    pub actions: Vec<Action>,
    /// The file it was read from.
    pub file: PathBuf,
}

/// One of an application's own actions: a new window, a private one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub exec: Vec<String>,
}

/// Where desktop entries live, the user's first.
pub fn dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    data_home
        .into_iter()
        .chain(data_dirs.split(':').filter(|dir| !dir.is_empty()).map(PathBuf::from))
        .map(|dir| dir.join("applications"))
        .collect()
}

/// The languages names are looked up in, best first, from the locale:
/// `ru_RU.UTF-8` gives `ru_RU`, then `ru`.
pub fn languages() -> Vec<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    languages_of(&locale)
}

fn languages_of(locale: &str) -> Vec<String> {
    // lang_COUNTRY.ENCODING@MODIFIER: the encoding plays no part.
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or_default();
    let (lang, country) = match rest.split_once('_') {
        Some((lang, country)) => (lang, Some(country)),
        None => (rest, None),
    };
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        return Vec::new();
    }
    let mut all = Vec::new();
    if let (Some(country), Some(modifier)) = (country, modifier) {
        all.push(format!("{lang}_{country}@{modifier}"));
    }
    if let Some(country) = country {
        all.push(format!("{lang}_{country}"));
    }
    if let Some(modifier) = modifier {
        all.push(format!("{lang}@{modifier}"));
    }
    all.push(lang.to_owned());
    all
}

/// The desktops this session is: `XDG_CURRENT_DESKTOP`, split.
fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|desktop| !desktop.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A value with its escapes undone: `\s` a space, `\n`, `\t`, `\r`, `\\`.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// A list value: split at `;` not escaped, the last one empty if it ends
/// with one.
fn list(value: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut now = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    if next == ';' {
                        now.push(';');
                    } else {
                        now.push('\\');
                        now.push(next);
                    }
                }
            }
            ';' => all.push(unescape(&std::mem::take(&mut now))),
            _ => now.push(c),
        }
    }
    if !now.is_empty() {
        all.push(unescape(&now));
    }
    all.into_iter().filter(|item| !item.is_empty()).collect()
}

/// The program and arguments of an Exec value, as the spec quotes them;
/// field codes for files and URLs gone (nothing is opened with it), `%i`
/// the icon, `%c` the name, `%k` the file, `%%` a percent sign.
pub fn exec(value: &str, name: &str, icon: Option<&str>, file: &Path) -> Vec<String> {
    let value = unescape(value);
    let mut words: Vec<(String, bool)> = Vec::new();
    let mut now = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                was_quoted = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    now.push(next);
                }
            }
            ' ' | '\t' if !quoted => {
                if !now.is_empty() || was_quoted {
                    words.push((std::mem::take(&mut now), was_quoted));
                }
                was_quoted = false;
            }
            _ => now.push(c),
        }
    }
    if !now.is_empty() || was_quoted {
        words.push((now, was_quoted));
    }
    let mut out = Vec::new();
    for (word, quoted) in words {
        if quoted {
            out.push(word);
            continue;
        }
        match word.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" => {
                if let Some(icon) = icon {
                    out.push("--icon".into());
                    out.push(icon.into());
                }
            }
            _ => {
                let mut kept = String::new();
                let mut chars = word.chars();
                while let Some(c) = chars.next() {
                    if c != '%' {
                        kept.push(c);
                        continue;
                    }
                    match chars.next() {
                        Some('%') => kept.push('%'),
                        Some('c') => kept.push_str(name),
                        Some('k') => kept.push_str(&file.to_string_lossy()),
                        // Any other code stands for nothing here.
                        _ => {}
                    }
                }
                if !kept.is_empty() {
                    out.push(kept);
                }
            }
        }
    }
    out
}

/// Each group of a desktop file and its keys, as written.
fn groups(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut all: Vec<(String, HashMap<String, String>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            all.push((name.to_owned(), HashMap::new()));
        } else if let (Some((key, value)), Some((_, keys))) = (line.split_once('='), all.last_mut()) {
            // The first of a key counts.
            keys.entry(key.trim().to_owned())
                .or_insert_with(|| value.trim().to_owned());
        }
    }
    all
}

/// A key in the user's language where there is one, else as written.
fn localized<'a>(keys: &'a HashMap<String, String>, key: &str, languages: &[String]) -> Option<&'a String> {
    languages
        .iter()
        .find_map(|lang| keys.get(&format!("{key}[{lang}]")))
        .or_else(|| keys.get(key))
}

/// Whether `program` is there to run: a path that is a file, or a name
/// found in `PATH`.
fn runs(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The application in desktop file `file` of id `id`, or None where it is
/// not one to show.
pub fn read(file: &Path, id: &str, text: &str, languages: &[String], desktops: &[String]) -> Option<App> {
    let groups = groups(text);
    let entry = &groups.iter().find(|(name, _)| name == "Desktop Entry")?.1;
    let yes = |key: &str| entry.get(key).is_some_and(|value| value == "true");
    if entry.get("Type").map(String::as_str) != Some("Application") || yes("Hidden") || yes("NoDisplay") {
        return None;
    }
    let shown_in = |key: &str| entry.get(key).map(|value| list(value));
    if let Some(only) = shown_in("OnlyShowIn")
        && !only.iter().any(|desktop| desktops.contains(desktop))
    {
        return None;
    }
    if let Some(not) = shown_in("NotShowIn")
        && not.iter().any(|desktop| desktops.contains(desktop))
    {
        return None;
    }
    if let Some(program) = entry.get("TryExec")
        && !runs(&unescape(program))
    {
        return None;
    }
    let name = unescape(localized(entry, "Name", languages)?);
    let plain_name = entry
        .get("Name")
        .map(|plain| unescape(plain))
        .filter(|plain| *plain != name);
    let icon = entry
        .get("Icon")
        .map(|icon| unescape(icon))
        .filter(|icon| !icon.is_empty());
    let command = exec(entry.get("Exec")?, &name, icon.as_deref(), file);
    if command.is_empty() {
        return None;
    }
    let actions = entry
        .get("Actions")
        .map(|value| list(value))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|action| {
            let keys = &groups
                .iter()
                .find(|(group, _)| *group == format!("Desktop Action {action}"))?
                .1;
            let name = unescape(localized(keys, "Name", languages)?);
            let icon = keys.get("Icon").map(|icon| unescape(icon)).or_else(|| icon.clone());
            let exec = exec(keys.get("Exec")?, &name, icon.as_deref(), file);
            (!exec.is_empty()).then_some(Action {
                id: action,
                name,
                icon,
                exec,
            })
        })
        .collect();
    let text = |key: &str| {
        localized(entry, key, languages)
            .map(|value| unescape(value))
            .filter(|value| !value.is_empty())
    };
    let mut keywords = localized(entry, "Keywords", languages)
        .map(|value| list(value))
        .unwrap_or_default();
    // The plain keywords too, to be found by them in any language.
    if let Some(plain) = entry.get("Keywords") {
        for word in list(plain) {
            if !keywords.contains(&word) {
                keywords.push(word);
            }
        }
    }
    Some(App {
        id: id.to_owned(),
        name,
        plain_name,
        generic: text("GenericName"),
        comment: text("Comment"),
        keywords,
        categories: entry.get("Categories").map(|value| list(value)).unwrap_or_default(),
        icon,
        exec: command,
        path: entry
            .get("Path")
            .map(|path| PathBuf::from(unescape(path)))
            .filter(|path| !path.as_os_str().is_empty()),
        terminal: yes("Terminal"),
        actions,
        file: file.to_owned(),
    })
}

/// Every desktop file under `dir`, with its id: the path below `dir`,
/// slashes as dashes, without `.desktop`.
fn files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(now) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&now) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if path.extension().is_some_and(|ext| ext == "desktop")
                && let Ok(below) = path.strip_prefix(dir)
            {
                let id = below.with_extension("").to_string_lossy().replace('/', "-");
                found.push((id, path));
            }
        }
    }
    found.sort();
    found
}

/// All the applications in `dirs`, the first of an id the one that counts,
/// even where it hides it; by name.
pub fn scan(dirs: &[PathBuf], languages: &[String], desktops: &[String]) -> Vec<App> {
    let mut seen = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        for (id, file) in files(dir) {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            apps.extend(read(&file, &id, &text, languages, desktops));
        }
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    apps
}

/// The applications, read again only once one of their directories (or
/// what a link to one points at now) changed.
#[derive(Default)]
pub struct Apps {
    apps: Vec<App>,
    seen: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Apps {
    /// Where each directory is now and when it last changed, its own
    /// directories with it: a new entry anywhere shows here.
    fn look(dirs: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>)> {
        let mut all = Vec::new();
        let mut todo: Vec<PathBuf> = dirs.to_vec();
        while let Some(dir) = todo.pop() {
            let real = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            let changed = std::fs::metadata(&real).and_then(|meta| meta.modified()).ok();
            if let Ok(entries) = std::fs::read_dir(&real) {
                todo.extend(entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()));
            }
            all.push((real, changed));
        }
        all
    }

    /// The applications as last read.
    pub fn last(&self) -> &[App] {
        &self.apps
    }

    /// The applications as they are now: read again if anything changed.
    pub fn now(&mut self) -> &[App] {
        let dirs = dirs();
        let seen = Self::look(&dirs);
        if seen != self.seen {
            self.apps = scan(&dirs, &languages(), &desktops());
            self.seen = seen;
        }
        &self.apps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "\
[Desktop Entry]
Type=Application
Name=Firefox
Name[ru]=Firefox
GenericName=Web Browser
GenericName[ru]=Веб-браузер
Comment=Browse the Web
Keywords=Internet;WWW;Browser;
Keywords[ru]=интернет;браузер;
Icon=firefox
Exec=firefox --name firefox %U
Categories=Network;WebBrowser;
Actions=new-window;new-private-window;

[Desktop Action new-window]
Name=New Window
Name[ru]=Новое окно
Exec=firefox --new-window %U

[Desktop Action new-private-window]
Name=New Private Window
Exec=firefox --private-window %U
";

    fn ru() -> Vec<String> {
        languages_of("ru_RU.UTF-8")
    }

    #[test]
    fn an_entry_reads_in_the_users_language_with_its_actions() {
        let app = read(Path::new("/a/firefox.desktop"), "firefox", FIREFOX, &ru(), &[]).unwrap();
        assert_eq!(app.name, "Firefox");
        assert_eq!(app.plain_name, None);
        assert_eq!(app.generic.as_deref(), Some("Веб-браузер"));
        assert_eq!(app.exec, ["firefox", "--name", "firefox"]);
        assert_eq!(app.keywords, ["интернет", "браузер", "Internet", "WWW", "Browser"]);
        assert_eq!(app.categories, ["Network", "WebBrowser"]);
        let actions: Vec<(&str, &str)> = app.actions.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
        assert_eq!(
            actions,
            [
                ("new-window", "Новое окно"),
                ("new-private-window", "New Private Window")
            ]
        );
        assert_eq!(app.actions[0].exec, ["firefox", "--new-window"]);
        assert_eq!(app.actions[0].icon.as_deref(), Some("firefox"));
    }

    #[test]
    fn the_locale_gives_its_languages_best_first() {
        assert_eq!(languages_of("ru_RU.UTF-8"), ["ru_RU", "ru"]);
        assert_eq!(languages_of("sr_RS@latin"), ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]);
        assert!(languages_of("C.UTF-8").is_empty());
    }

    #[test]
    fn exec_is_split_as_the_spec_quotes_it() {
        let file = Path::new("/a/b.desktop");
        assert_eq!(
            exec(r#"sh -c "echo \\"hi there\\" && echo \\$HOME" %F"#, "B", None, file),
            ["sh", "-c", r#"echo "hi there" && echo $HOME"#]
        );
        assert_eq!(
            exec("app %i --name=%c 100%%", "B", Some("b"), file),
            ["app", "--icon", "b", "--name=B", "100%"]
        );
        assert_eq!(exec(r#"app "" %k"#, "B", None, file), ["app", "", "/a/b.desktop"]);
    }

    #[test]
    fn what_is_not_to_show_is_left_out() {
        let base = "[Desktop Entry]\nType=Application\nName=A\nExec=true\n";
        let read = |extra: &str, desktops: &[&str]| {
            let desktops: Vec<String> = desktops.iter().map(|d| d.to_string()).collect();
            read(Path::new("/a.desktop"), "a", &format!("{base}{extra}"), &[], &desktops).is_some()
        };
        assert!(read("", &[]));
        assert!(!read("NoDisplay=true\n", &[]));
        assert!(!read("Hidden=true\n", &[]));
        assert!(!read("OnlyShowIn=GNOME;\n", &["niri"]));
        assert!(read("OnlyShowIn=GNOME;niri;\n", &["niri"]));
        assert!(!read("NotShowIn=niri;\n", &["niri"]));
        assert!(!read("TryExec=/no/such/program\n", &[]));
        let link = "[Desktop Entry]\nType=Link\nName=A\nURL=https://a\n";
        assert!(super::read(Path::new("/a.desktop"), "a", link, &[], &[]).is_none());
    }

    #[test]
    fn the_first_of_an_id_counts_even_where_it_hides_it() {
        let root = std::env::temp_dir().join(format!("yokoso-apps-{}", std::process::id()));
        let (user, system) = (root.join("user"), root.join("system"));
        let write = |dir: &Path, name: &str, text: &str| {
            std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
            std::fs::write(dir.join(name), text).unwrap();
        };
        let app = |name: &str| format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n");
        write(&user, "editor.desktop", &app("Mine"));
        write(&system, "editor.desktop", &app("Theirs"));
        write(
            &user,
            "gone.desktop",
            "[Desktop Entry]\nType=Application\nName=Gone\nExec=true\nHidden=true\n",
        );
        write(&system, "gone.desktop", &app("Still"));
        write(&system, "kde/dolphin.desktop", &app("Dolphin"));
        let apps = scan(&[user, system], &[], &[]);
        let found: Vec<(&str, &str)> = apps.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
        assert_eq!(found, [("kde-dolphin", "Dolphin"), ("editor", "Mine")]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
