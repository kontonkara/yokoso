//! Niri keybindings parser for the launcher's `/keys` cheatsheet mode.
//!
//! Reads `~/.config/niri/config.kdl` (following `include` directives with cycle
//! and depth guards), extracts `binds { ... }` entries with their key combo,
//! `hotkey-overlay-title`, action/command, and optional `// @section` / `// @ignore`
//! comment annotations.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const MAX_INCLUDE_DEPTH: usize = 8;

/// One keybinding parsed from niri's KDL configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    /// Key combination (e.g. `"Mod+T"`, `"Mod+Page_Down"`).
    pub combo: String,
    /// Human-readable description (`hotkey-overlay-title` or humanized action).
    pub title: String,
    /// Raw action and arguments (e.g. `"spawn kitty"`, `"focus-workspace 1"`).
    pub action: String,
    /// Optional section header from a preceding `// @section <Name>` comment.
    pub section: String,
}

/// Default path to niri's user configuration (`$XDG_CONFIG_HOME/niri/config.kdl`).
pub fn config_path() -> PathBuf {
    if let Ok(path) = std::env::var("NIRI_CONFIG")
        && !path.trim().is_empty()
    {
        return expand_tilde(path.trim());
    }
    if let Ok(dir) = std::env::var("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return PathBuf::from(dir).join("niri/config.kdl");
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".config/niri/config.kdl")
}

/// Loads all keybindings from niri's active config (following `include`s).
pub fn load() -> Vec<Bind> {
    load_from(&config_path())
}

/// Loads keybindings starting at `path`, following recursive `include` directives.
pub fn load_from(path: &Path) -> Vec<Bind> {
    let mut visited = HashSet::new();
    let mut binds = Vec::new();
    load_recursive(path, 0, &mut visited, &mut binds);
    binds
}

/// Parses keybindings from a single KDL document string (without following disk includes).
#[cfg(test)]
pub fn parse_str(content: &str) -> Vec<Bind> {
    let mut binds = Vec::new();
    let mut includes = Vec::new();
    parse_doc(content, &mut binds, &mut includes);
    binds
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

fn load_recursive(path: &Path, depth: usize, visited: &mut HashSet<PathBuf>, out: &mut Vec<Bind>) {
    if depth > MAX_INCLUDE_DEPTH {
        return;
    }
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
        return;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    let mut includes = Vec::new();
    parse_doc(&content, out, &mut includes);
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    for inc in includes {
        let target = if inc.starts_with("~/") || inc.starts_with('/') {
            expand_tilde(&inc)
        } else {
            base.join(inc)
        };
        load_recursive(&target, depth + 1, visited, out);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Word(String),
    Str(String),
    Prop(String, PropVal),
    LBrace,
    RBrace,
    Sep,
    SlashDash,
    Comment(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PropVal {
    Str(String),
    Null,
    Other(String),
}

/// Minimal KDL tokenizer sufficient for niri config files: handles quoted
/// strings with escapes, raw strings, line comments, nested `/* */` comments,
/// slashdash `/-`, braces, semicolons, newlines, and `key=val` properties.
fn tokenize(src: &str) -> Vec<Tok> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();

    while i < len {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' => i += 1,
            b'\n' | b';' => {
                out.push(Tok::Sep);
                i += 1;
            }
            b'{' => {
                out.push(Tok::LBrace);
                i += 1;
            }
            b'}' => {
                out.push(Tok::RBrace);
                i += 1;
            }
            b'\\' => {
                // Line continuation: skip backslash and whitespace up to newline.
                i += 1;
                while i < len && matches!(bytes[i], b' ' | b'\t' | b'\r') {
                    i += 1;
                }
                if i < len && bytes[i] == b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                let start = i;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                let text = src[start..i].trim().to_owned();
                if !text.is_empty() {
                    out.push(Tok::Comment(text));
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                let mut depth = 1usize;
                while i + 1 < len && depth > 0 {
                    if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'-' => {
                out.push(Tok::SlashDash);
                i += 2;
            }
            b'"' => {
                let (s, next) = read_quoted(src, i);
                i = next;
                if i < len && bytes[i] == b'=' {
                    let (val, next) = read_prop_val(src, i + 1);
                    i = next;
                    out.push(Tok::Prop(s, val));
                } else {
                    out.push(Tok::Str(s));
                }
            }
            b'r' if i + 1 < len && (bytes[i + 1] == b'#' || bytes[i + 1] == b'"') => {
                let (s, next) = read_raw_string(src, i + 1);
                i = next;
                out.push(Tok::Str(s));
            }
            b'#' if i + 1 < len && (bytes[i + 1] == b'#' || bytes[i + 1] == b'"') => {
                let (s, next) = read_raw_string(src, i);
                i = next;
                out.push(Tok::Str(s));
            }
            _ => {
                let start = i;
                while i < len && !is_delim(bytes[i]) {
                    i += 1;
                }
                let word = src[start..i].to_owned();
                if i < len && bytes[i] == b'=' {
                    let (val, next) = read_prop_val(src, i + 1);
                    i = next;
                    out.push(Tok::Prop(word, val));
                } else if !word.is_empty() {
                    out.push(Tok::Word(word));
                } else {
                    i += 1;
                }
            }
        }
    }
    out
}

fn is_delim(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t' | b'\r' | b'\n' | b';' | b'{' | b'}' | b'=' | b'"' | b'\\'
    )
}

fn read_quoted(src: &str, start: usize) -> (String, usize) {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = start + 1;
    let mut out = String::new();
    while i < len {
        let b = bytes[i];
        if b == b'\\' && i + 1 < len {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                other => out.push(other as char),
            }
            i += 1;
        } else if b == b'"' {
            i += 1;
            break;
        } else {
            let ch = src[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, i)
}

fn read_raw_string(src: &str, start: usize) -> (String, usize) {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = start;
    let mut hashes = 0usize;
    while i < len && bytes[i] == b'#' {
        hashes += 1;
        i += 1;
    }
    if i >= len || bytes[i] != b'"' {
        return (src[start..i].to_owned(), i);
    }
    i += 1;
    let content_start = i;
    while i < len {
        if bytes[i] == b'"' {
            let mut matched = 0;
            while matched < hashes && i + 1 + matched < len && bytes[i + 1 + matched] == b'#' {
                matched += 1;
            }
            if matched == hashes {
                let s = src[content_start..i].to_owned();
                return (s, i + 1 + hashes);
            }
        }
        i += 1;
    }
    (src[content_start..].to_owned(), len)
}

fn read_prop_val(src: &str, start: usize) -> (PropVal, usize) {
    let bytes = src.as_bytes();
    let len = bytes.len();
    if start >= len {
        return (PropVal::Other(String::new()), start);
    }
    if bytes[start] == b'"' {
        let (s, next) = read_quoted(src, start);
        return (PropVal::Str(s), next);
    }
    if bytes[start] == b'r' && start + 1 < len && (bytes[start + 1] == b'#' || bytes[start + 1] == b'"') {
        let (s, next) = read_raw_string(src, start + 1);
        return (PropVal::Str(s), next);
    }
    if bytes[start] == b'#' && start + 1 < len && (bytes[start + 1] == b'#' || bytes[start + 1] == b'"') {
        let (s, next) = read_raw_string(src, start);
        return (PropVal::Str(s), next);
    }
    let mut i = start;
    while i < len && !is_delim(bytes[i]) {
        i += 1;
    }
    let word = &src[start..i];
    if word == "null" || word == "#null" {
        (PropVal::Null, i)
    } else {
        (PropVal::Other(word.to_owned()), i)
    }
}

fn skip_block(toks: &[Tok], mut idx: usize) -> usize {
    // Expects `toks[idx] == Tok::LBrace`.
    if !matches!(toks.get(idx), Some(Tok::LBrace)) {
        return idx;
    }
    idx += 1;
    let mut depth = 1usize;
    while idx < toks.len() && depth > 0 {
        match toks[idx] {
            Tok::LBrace => depth += 1,
            Tok::RBrace => depth -= 1,
            _ => {}
        }
        idx += 1;
    }
    idx
}

fn skip_node(toks: &[Tok], mut idx: usize) -> usize {
    while idx < toks.len() {
        match toks[idx] {
            Tok::Sep => return idx + 1,
            Tok::RBrace => return idx,
            Tok::LBrace => return skip_block(toks, idx),
            _ => idx += 1,
        }
    }
    idx
}

fn parse_doc(src: &str, out: &mut Vec<Bind>, includes: &mut Vec<String>) {
    let toks = tokenize(src);
    let mut i = 0;
    let mut section = String::new();
    while i < toks.len() {
        match &toks[i] {
            Tok::Sep | Tok::RBrace => i += 1,
            Tok::Comment(text) => {
                if let Some(name) = parse_section(text) {
                    section = name;
                }
                i += 1;
            }
            Tok::SlashDash => {
                i += 1;
                i = skip_node(&toks, i);
            }
            Tok::Word(name) if name == "include" => {
                i += 1;
                while i < toks.len() && !matches!(toks[i], Tok::Sep | Tok::LBrace | Tok::RBrace) {
                    if let Tok::Str(path) = &toks[i] {
                        includes.push(path.clone());
                    }
                    i += 1;
                }
            }
            Tok::Word(name) if name == "binds" => {
                i += 1;
                while i < toks.len() && !matches!(toks[i], Tok::LBrace | Tok::Sep | Tok::RBrace) {
                    i += 1;
                }
                if matches!(toks.get(i), Some(Tok::LBrace)) {
                    i = parse_binds_block(&toks, i + 1, &section, out);
                }
            }
            _ => {
                i = skip_node(&toks, i);
            }
        }
    }
}

fn parse_section(comment: &str) -> Option<String> {
    let rest = comment.strip_prefix("@section")?;
    let name = rest.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn parse_binds_block(toks: &[Tok], mut i: usize, initial_section: &str, out: &mut Vec<Bind>) -> usize {
    let mut section = initial_section.to_owned();
    let mut ignore_next = false;
    let mut ignore_block = false;

    while i < toks.len() {
        match &toks[i] {
            Tok::RBrace => return i + 1,
            Tok::Sep => i += 1,
            Tok::Comment(text) => {
                if let Some(name) = parse_section(text) {
                    section = name;
                } else if text == "@ignore-start" {
                    ignore_block = true;
                } else if text == "@ignore-end" {
                    ignore_block = false;
                } else if text == "@ignore" || text.starts_with("@ignore ") {
                    ignore_next = true;
                }
                i += 1;
            }
            Tok::SlashDash => {
                i += 1;
                i = skip_node(toks, i);
            }
            Tok::Word(combo) | Tok::Str(combo) => {
                let combo = combo.clone();
                i += 1;
                let mut overlay_title: Option<Option<String>> = None;
                while i < toks.len() && !matches!(toks[i], Tok::LBrace | Tok::Sep | Tok::RBrace) {
                    if let Tok::Prop(k, v) = &toks[i]
                        && k == "hotkey-overlay-title"
                    {
                        overlay_title = Some(match v {
                            PropVal::Str(s) => Some(s.clone()),
                            PropVal::Null => None,
                            PropVal::Other(s) => Some(s.clone()),
                        });
                    }
                    i += 1;
                }
                let action_tokens = if matches!(toks.get(i), Some(Tok::LBrace)) {
                    let (tokens, next) = collect_action(toks, i + 1);
                    i = next;
                    tokens
                } else {
                    Vec::new()
                };
                let ignored = ignore_block || std::mem::take(&mut ignore_next);
                let hidden = matches!(overlay_title, Some(None));
                if !ignored && !hidden && !action_tokens.is_empty() {
                    let action = format_action(&action_tokens);
                    let title = match overlay_title {
                        Some(Some(custom)) if !custom.trim().is_empty() => custom,
                        _ => humanize_action(&action_tokens),
                    };
                    out.push(Bind {
                        combo,
                        title,
                        action,
                        section: section.clone(),
                    });
                }
            }
            _ => {
                i = skip_node(toks, i);
            }
        }
    }
    i
}

/// Collects the primary action command and arguments inside a bind's `{ ... }`.
fn collect_action(toks: &[Tok], mut i: usize) -> (Vec<String>, usize) {
    let mut parts = Vec::new();
    let mut depth = 1usize;
    let mut done_first = false;
    while i < toks.len() && depth > 0 {
        match &toks[i] {
            Tok::LBrace => {
                depth += 1;
                i += 1;
            }
            Tok::RBrace => {
                depth -= 1;
                i += 1;
            }
            Tok::SlashDash if depth == 1 => {
                i += 1;
                i = skip_node(toks, i);
            }
            Tok::Sep if depth == 1 => {
                if !parts.is_empty() {
                    done_first = true;
                }
                i += 1;
            }
            Tok::Word(w) | Tok::Str(w) if depth == 1 && !done_first => {
                parts.push(w.clone());
                i += 1;
            }
            Tok::Prop(k, v) if depth == 1 && !done_first => {
                let val = match v {
                    PropVal::Str(s) | PropVal::Other(s) => s.as_str(),
                    PropVal::Null => "null",
                };
                parts.push(format!("{k}={val}"));
                i += 1;
            }
            _ => i += 1,
        }
    }
    (parts, i)
}

fn format_action(parts: &[String]) -> String {
    parts.join(" ")
}

fn humanize_action(parts: &[String]) -> String {
    let Some((first, rest)) = parts.split_first() else {
        return String::new();
    };
    if first == "spawn" || first == "spawn-sh" {
        return if rest.is_empty() { first.clone() } else { rest.join(" ") };
    }
    let words = first.replace('-', " ");
    let mut chars = words.chars();
    let titled = match chars.next() {
        Some(ch) => ch.to_uppercase().chain(chars).collect::<String>(),
        None => String::new(),
    };
    if rest.is_empty() {
        titled
    } else {
        format!("{titled} {}", rest.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_binds_sections_titles_and_ignores_shaders() {
        let kdl = r#"
animations {
    window-close {
        custom-shader "vec4 close() { return vec4(0.0); }"
    }
}
binds {
    // @section Apps
    Mod+T hotkey-overlay-title="Open a Terminal: kitty" { spawn "kitty"; }
    "Mod+Page_Down" { focus-workspace-down; }
    Mod+1 { focus-workspace 1; }
    // @ignore
    Mod+X { quit; }
    Mod+H hotkey-overlay-title=null { show-hotkey-overlay; }
    /- Mod+Z { close-window; }
    // @section Audio
    XF86AudioRaiseVolume allow-when-locked=true {
        spawn "wpctl" "set-volume" "@DEFAULT_AUDIO_SINK@" "5%+"
    }
}
"#;
        let binds = parse_str(kdl);
        assert_eq!(binds.len(), 4);
        assert_eq!(binds[0].combo, "Mod+T");
        assert_eq!(binds[0].title, "Open a Terminal: kitty");
        assert_eq!(binds[0].action, "spawn kitty");
        assert_eq!(binds[0].section, "Apps");

        assert_eq!(binds[1].combo, "Mod+Page_Down");
        assert_eq!(binds[1].title, "Focus workspace down");
        assert_eq!(binds[1].section, "Apps");

        assert_eq!(binds[2].combo, "Mod+1");
        assert_eq!(binds[2].title, "Focus workspace 1");

        assert_eq!(binds[3].combo, "XF86AudioRaiseVolume");
        assert_eq!(binds[3].title, "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+");
        assert_eq!(binds[3].section, "Audio");
    }

    #[test]
    fn follows_includes_and_guards_against_cycles() {
        let dir = std::env::temp_dir().join(format!("yokoso-keys-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("config.kdl");
        let extra = dir.join("extra.kdl");
        std::fs::write(
            &main,
            "include \"extra.kdl\" optional=true\nbinds {\n    Mod+Q { close-window; }\n}\n",
        )
        .unwrap();
        std::fs::write(
            &extra,
            "include \"config.kdl\"\nbinds {\n    Mod+F { fullscreen-window; }\n}\n",
        )
        .unwrap();

        let binds = load_from(&main);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(binds.len(), 2);
        assert!(binds.iter().any(|b| b.combo == "Mod+Q" && b.title == "Close window"));
        assert!(
            binds
                .iter()
                .any(|b| b.combo == "Mod+F" && b.title == "Fullscreen window")
        );
    }
}
