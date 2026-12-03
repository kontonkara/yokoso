//! Path expansion helper (`~` and empty paths expand to `$HOME`).

use std::path::PathBuf;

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
}
