//! What the settings window changes: `overrides.toml`, key by key, over
//! `config.toml`. A key set back to what lies beneath it is taken out, so
//! the file holds only what was changed here; `config.toml` is never
//! written.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::{self, Config};

/// A key, from its table down: `["bar", "height"]`.
pub type Key = &'static [&'static str];

pub struct Store {
    dir: PathBuf,
    /// `config.toml`'s table: what Nix or a hand wrote. Empty while broken.
    base: toml::Table,
    /// `overrides.toml`'s.
    over: toml::Table,
    /// The config in force: the last good one.
    pub config: Config,
    /// What is wrong with either file, where.
    pub error: Option<String>,
    /// `overrides.toml` can't be read: it is not written over, but reset.
    over_broken: bool,
}

/// What the file says first.
const HEADER: &str = "# Written by the yokoso settings window: what was changed there over\n# config.toml. Edit it by hand, or take it into your config and remove it.\n\n";

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let mut store = Self {
            dir,
            base: toml::Table::new(),
            over: toml::Table::new(),
            config: Config::default(),
            error: None,
            over_broken: false,
        };
        store.reload();
        store
    }

    fn path(&self, at: usize) -> PathBuf {
        self.dir.join(config::FILES[at])
    }

    /// Reads both files again: one changed on disk. True if what is in
    /// force changed.
    pub fn reload(&mut self) -> bool {
        let mut errors = Vec::new();
        self.base = config::read(&self.path(0)).unwrap_or_else(|error| {
            errors.push(error);
            toml::Table::new()
        });
        match config::read(&self.path(1)) {
            Ok(over) => {
                self.over = over;
                self.over_broken = false;
            }
            Err(error) => {
                errors.push(error);
                self.over = toml::Table::new();
                self.over_broken = true;
            }
        }
        let loaded = config::load(&self.dir);
        if let Err(error) = &loaded
            && errors.is_empty()
        {
            errors.push(error.clone());
        }
        self.error = (!errors.is_empty()).then(|| errors.join("\n"));
        match loaded {
            Ok(config) if config != self.config => {
                self.config = config;
                true
            }
            _ => false,
        }
    }

    /// Whether `key` is changed here over the config.
    pub fn changed(&self, key: Key) -> bool {
        find(&self.over, key).is_some()
    }

    /// How many keys are changed here.
    pub fn count(&self) -> usize {
        fn leaves(table: &toml::Table) -> usize {
            table
                .values()
                .map(|value| match value {
                    toml::Value::Table(inner) => leaves(inner),
                    _ => 1,
                })
                .sum()
        }
        leaves(&self.over)
    }

    /// `key` to `value`: kept here unless it is what lies beneath, and only
    /// if the config takes it.
    pub fn set(&mut self, key: Key, value: toml::Value) -> Result<(), String> {
        let beneath = self.beneath(key);
        let mut over = self.over.clone();
        if beneath.as_ref().is_some_and(|beneath| same(beneath, &value)) {
            remove(&mut over, key);
        } else {
            insert(&mut over, key, value);
        }
        let mut merged = self.base.clone();
        config::lay_over(&mut merged, over.clone());
        Config::deserialize(toml::Value::Table(merged)).map_err(|error| error.message().to_owned())?;
        self.write(over)
    }

    /// `key` back to what lies beneath.
    pub fn reset(&mut self, key: Key) -> Result<(), String> {
        let mut over = self.over.clone();
        remove(&mut over, key);
        self.write(over)
    }

    /// Every top-level section in `sections` back to what lies beneath.
    pub fn reset_sections(&mut self, sections: &[&str]) -> Result<(), String> {
        let mut over = self.over.clone();
        for section in sections {
            over.remove(*section);
        }
        self.write(over)
    }

    /// Everything back to the config: the file is emptied. A broken one too.
    pub fn reset_all(&mut self) -> Result<(), String> {
        self.over_broken = false;
        self.write(toml::Table::new())
    }

    /// What `key` is without what was changed here: the config's, else the
    /// default.
    fn beneath(&self, key: Key) -> Option<toml::Value> {
        let mut table = match toml::Table::try_from(Config::default()) {
            Ok(table) => table,
            Err(error) => {
                tracing::warn!(%error, "the defaults as a table");
                return None;
            }
        };
        config::lay_over(&mut table, self.base.clone());
        find(&table, key).cloned()
    }

    /// `over` to the file, whole, as one rename: the shell never reads it
    /// half written.
    fn write(&mut self, over: toml::Table) -> Result<(), String> {
        if self.over_broken {
            return Err(format!(
                "{} can't be read: fix it, or reset all",
                self.path(1).display()
            ));
        }
        let path = self.path(1);
        let text = toml::to_string(&over).map_err(|error| error.to_string())?;
        let new = path.with_extension("toml.new");
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(&new, format!("{HEADER}{text}")))
            .and_then(|()| std::fs::rename(&new, &path))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        self.over = over;
        self.reload();
        Ok(())
    }

    /// What is changed here, as a table.
    pub fn over(&self) -> &toml::Table {
        &self.over
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn find<'a>(table: &'a toml::Table, key: &[&str]) -> Option<&'a toml::Value> {
    let (last, path) = key.split_last()?;
    let mut table = table;
    for part in path {
        table = table.get(*part)?.as_table()?;
    }
    table.get(*last)
}

fn insert(table: &mut toml::Table, key: &[&str], value: toml::Value) {
    let Some((last, path)) = key.split_last() else { return };
    let mut table = table;
    for part in path {
        let entry = table
            .entry(part.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if !entry.is_table() {
            *entry = toml::Value::Table(toml::Table::new());
        }
        let Some(inner) = entry.as_table_mut() else { return };
        table = inner;
    }
    table.insert(last.to_string(), value);
}

/// Takes `key` out, and the tables it leaves empty.
fn remove(table: &mut toml::Table, key: &[&str]) {
    let Some((first, rest)) = key.split_first() else { return };
    if rest.is_empty() {
        table.remove(*first);
        return;
    }
    if let Some(toml::Value::Table(inner)) = table.get_mut(*first) {
        remove(inner, rest);
        if inner.is_empty() {
            table.remove(*first);
        }
    }
}

/// Alike as the config reads them: 40 and 40.0 are one number, and a number
/// that went through an f32 is still the one written.
fn same(a: &toml::Value, b: &toml::Value) -> bool {
    use toml::Value::{Array, Float, Integer, Table};
    let number = |value: &toml::Value| match value {
        Integer(i) => Some(*i as f64),
        Float(f) => Some(*f),
        _ => None,
    };
    match (a, b) {
        (Array(a), Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Table(a), Table(b)) => a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b))),
        _ => match (number(a), number(b)) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0),
            _ => a == b,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(test: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yokoso-store-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, source) in files {
            std::fs::write(dir.join(name), source).unwrap();
        }
        dir
    }

    fn written(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("overrides.toml")).unwrap_or_default()
    }

    #[test]
    fn only_what_differs_from_beneath_is_written_and_the_config_is_never_touched() {
        let config = "[bar]\nheight = 36\n";
        let dir = dir_with("only", &[("config.toml", config)]);
        let mut store = Store::open(dir.clone());
        store.set(&["bar", "height"], toml::Value::Float(48.0)).unwrap();
        store
            .set(&["look", "theme"], toml::Value::String("light".into()))
            .unwrap();
        assert_eq!(store.config.bar.height, 48.0);
        assert!(store.changed(&["bar", "height"]) && store.changed(&["look", "theme"]));
        assert_eq!(store.count(), 2);
        assert!(written(&dir).contains("height = 48"), "{}", written(&dir));
        // Back to the config's 36, and to the default dark: both gone.
        store.set(&["bar", "height"], toml::Value::Integer(36)).unwrap();
        store
            .set(&["look", "theme"], toml::Value::String("dark".into()))
            .unwrap();
        assert!(store.over().is_empty(), "{:?}", store.over());
        assert!(!written(&dir).contains('['), "{}", written(&dir));
        assert_eq!(std::fs::read_to_string(dir.join("config.toml")).unwrap(), config);
    }

    #[test]
    fn a_speed_that_went_through_an_f32_is_the_default_still() {
        let dir = dir_with("f32", &[]);
        let mut store = Store::open(dir);
        store.set(&["motion", "speed"], toml::Value::Float(1.15)).unwrap();
        assert!(!store.changed(&["motion", "speed"]));
    }

    #[test]
    fn what_the_config_does_not_take_is_not_written() {
        let dir = dir_with("bad", &[]);
        let mut store = Store::open(dir.clone());
        let error = store.set(&["motion", "speed"], toml::Value::Float(9.0)).unwrap_err();
        assert!(error.contains("speed 9"), "{error}");
        assert_eq!(written(&dir), "");
    }

    #[test]
    fn one_key_and_all_come_back_and_a_broken_file_is_only_reset() {
        let dir = dir_with("reset", &[]);
        let mut store = Store::open(dir.clone());
        store.set(&["bar", "height"], toml::Value::Float(48.0)).unwrap();
        store.set(&["bar", "margin"], toml::Value::Float(4.0)).unwrap();
        store.reset(&["bar", "height"]).unwrap();
        assert!(!store.changed(&["bar", "height"]) && store.changed(&["bar", "margin"]));
        store.reset_all().unwrap();
        assert_eq!(store.count(), 0);
        std::fs::write(dir.join("overrides.toml"), "[bar\n").unwrap();
        store.reload();
        assert!(store.error.as_deref().unwrap_or_default().contains("overrides.toml:1:"));
        assert!(store.set(&["bar", "height"], toml::Value::Float(48.0)).is_err());
        assert_eq!(written(&dir), "[bar\n", "a broken file is not written over");
        store.reset_all().unwrap();
        assert!(store.error.is_none());
    }

    #[test]
    fn a_broken_config_is_said_and_the_last_good_one_stays() {
        let dir = dir_with("broken", &[("config.toml", "[bar]\nheight = 30\n")]);
        let mut store = Store::open(dir.clone());
        std::fs::write(dir.join("config.toml"), "[bar]\nheight = = 3\n").unwrap();
        store.reload();
        assert!(store.error.as_deref().unwrap_or_default().contains("config.toml:2:"));
        assert_eq!(store.config.bar.height, 30.0);
    }

    #[test]
    fn reset_sections_clears_only_the_requested_tables() {
        let dir = dir_with("sections", &[]);
        let mut store = Store::open(dir);
        store.set(&["bar", "height"], toml::Value::Float(48.0)).unwrap();
        store.set(&["look", "radius"], toml::Value::Float(14.0)).unwrap();
        store.set(&["motion", "speed"], toml::Value::Float(1.5)).unwrap();
        store.reset_sections(&["look", "motion"]).unwrap();
        assert!(!store.changed(&["look", "radius"]));
        assert!(!store.changed(&["motion", "speed"]));
        assert!(store.changed(&["bar", "height"]));
    }
}
