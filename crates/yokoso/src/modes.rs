//! Modes of the launcher made of scripts: one command lists a mode's rows,
//! a line each, and another is run with the row used.

use crate::config::Custom;

/// The words the launcher's own modes are typed and named by: taken.
pub const TAKEN: [&str; 9] = [
    "apps", "win", "windows", "calc", "emoji", "file", "files", "set", "settings",
];
/// A name's letters, at most, and as many modes: their tabs fit beside the
/// launcher's own.
const NAME_MOST: usize = 16;
const MODES_MOST: usize = 12;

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
        let many: Vec<Custom> = (0..13).map(|at| mode(&format!("mode-{at}"))).collect();
        assert_eq!(check(&many[..12]), Ok(()));
        assert!(check(&many).unwrap_err().contains("12 at most"));
    }
}
