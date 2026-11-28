//! Finding applications by what is typed: how well each fits, then how
//! much it is used, as launched lately rather than ever, and what was
//! launched after the same words before first of all.

use std::{collections::HashMap, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::apps::App;

/// How far a launch counts after two weeks: half.
const HALF_LIFE: f64 = 14.0 * 24.0 * 3600.0;
/// At most this many found.
const MOST: usize = 50;

/// How well `query` fits `field`: 4 the whole of it, 3 its start, 2 the
/// start of a word in it, 1 its letters in order; 0 not at all. Both
/// lowercase.
pub fn fit(field: &str, query: &str) -> u8 {
    if query.is_empty() {
        return 0;
    }
    if field == query {
        return 4;
    }
    if field.starts_with(query) {
        return 3;
    }
    let words = field
        .char_indices()
        .filter(|(at, _)| *at > 0)
        .filter(|(at, _)| field[..*at].ends_with(|c: char| !c.is_alphanumeric()));
    if words.into_iter().any(|(at, _)| field[at..].starts_with(query)) {
        return 2;
    }
    let mut letters = field.chars();
    if query.chars().all(|wanted| letters.any(|c| c == wanted)) {
        return 1;
    }
    0
}

/// Points for a fit on the field `rank` places down: the whole of the
/// name best of all.
fn points(level: u8, rank: usize) -> f64 {
    let base = if level == 4 { 24.0 } else { f64::from(level) * 4.0 };
    base - rank as f64
}

/// The id without its reverse domain: `Nautilus` for `org.gnome.Nautilus`.
fn short_id(id: &str) -> &str {
    id.rsplit('.').next().unwrap_or(id)
}

/// How well `query` fits `app`, over its fields in order: name, plain
/// name, generic name, keywords, short id, id. None where none fits.
fn app_points(app: &App, query: &str) -> Option<f64> {
    let mut fields: Vec<String> = vec![app.name.to_lowercase()];
    fields.extend(app.plain_name.as_ref().map(|name| name.to_lowercase()));
    fields.extend(app.generic.as_ref().map(|name| name.to_lowercase()));
    fields.extend(app.keywords.iter().map(|word| word.to_lowercase()));
    fields.push(short_id(&app.id).to_lowercase());
    fields.push(app.id.to_lowercase());
    fields
        .iter()
        .enumerate()
        .filter_map(|(rank, field)| match fit(field, query) {
            0 => None,
            level => Some(points(level, rank.min(5))),
        })
        .reduce(f64::max)
}

/// One launch remembered: how much it counts as of `at`, seconds.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Use {
    pub score: f64,
    pub at: u64,
}

impl Use {
    /// How much it counts at `now`, halving every two weeks.
    pub fn now(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.at) as f64;
        self.score * 0.5f64.powf(age / HALF_LIFE)
    }
}

/// What was launched, how much lately, and after which words.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Launches {
    #[serde(default)]
    pub apps: HashMap<String, Use>,
    /// Words typed, and how often each app was launched after them.
    #[serde(default)]
    pub learned: HashMap<String, HashMap<String, u32>>,
    /// Emoji picked, the latest first.
    #[serde(default)]
    pub emoji: Vec<String>,
}

impl Launches {
    pub fn path() -> PathBuf {
        crate::notes::Store::path().with_file_name("launches.json")
    }

    /// As kept, or none yet.
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Kept, whole, by one rename.
    pub fn save(&self) {
        let path = Self::path();
        let fresh = path.with_extension("json.new");
        let written = serde_json::to_string(self)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
                std::fs::write(&fresh, text)?;
                std::fs::rename(&fresh, &path)
            });
        if let Err(error) = written {
            tracing::warn!(%error, "launches not kept");
        }
    }

    /// `id` launched at `now` after `typed`.
    pub fn launched(&mut self, id: &str, typed: &str, now: u64) {
        let used = self.apps.entry(id.to_owned()).or_default();
        *used = Use {
            score: used.now(now) + 1.0,
            at: now,
        };
        let typed = typed.trim().to_lowercase();
        if !typed.is_empty() {
            *self.learned.entry(typed).or_default().entry(id.to_owned()).or_default() += 1;
        }
    }

    /// `emoji` picked: first among the recent ones, two dozen kept.
    pub fn picked(&mut self, emoji: &str) {
        self.emoji.retain(|known| known != emoji);
        self.emoji.insert(0, emoji.to_owned());
        self.emoji.truncate(24);
    }

    /// How much `id` is used, as a bonus: nothing for one launch, at most 6.
    fn bonus(&self, id: &str, now: u64) -> f64 {
        let used = self.apps.get(id).map_or(0.0, |used| used.now(now));
        ((1.0 + used).log2() - 1.0).clamp(0.0, 6.0)
    }

    /// How often `id` was launched after exactly `query`.
    fn after(&self, query: &str, id: &str) -> u32 {
        self.learned
            .get(query)
            .and_then(|ids| ids.get(id))
            .copied()
            .unwrap_or(0)
    }
}

/// What a search found: an application, or one of its actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    App(usize),
    Action(usize, usize),
}

/// The applications fit for `query`, best first, but for the `hidden`:
/// with nothing typed, all of them, the `pinned` first in their order, then
/// the most used; else what was launched after these words before, then
/// how well each fits with how much it is used; its actions just under it
/// where they fit as well.
pub fn search(
    apps: &[App],
    query: &str,
    launches: &Launches,
    pinned: &[String],
    hidden: &[String],
    now: u64,
) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    let shown = |app: &App| !hidden.contains(&app.id);
    let used = |app: &App| launches.apps.get(&app.id).map_or(0.0, |used| used.now(now));
    let mut found: Vec<(Hit, f64, f64, u32)> = Vec::new();
    for (at, app) in apps.iter().enumerate().filter(|(_, app)| shown(app)) {
        if query.is_empty() {
            let pin = pinned.iter().position(|id| *id == app.id);
            let rank = pin.map_or(0.0, |pin| 1e6 - pin as f64);
            found.push((Hit::App(at), rank, used(app), 0));
            continue;
        }
        let Some(fits) = app_points(app, &query) else {
            // An action may fit where its app does not: "private" for a
            // browser's private window.
            for (number, action) in app.actions.iter().enumerate() {
                if query.chars().count() >= 2 && fit(&action.name.to_lowercase(), &query) >= 2 {
                    let points = points(fit(&action.name.to_lowercase(), &query), 2) - 0.5;
                    found.push((
                        Hit::Action(at, number),
                        points + launches.bonus(&app.id, now),
                        used(app),
                        0,
                    ));
                }
            }
            continue;
        };
        let points = fits + launches.bonus(&app.id, now);
        found.push((Hit::App(at), points, used(app), launches.after(&query, &app.id)));
        if query.chars().count() >= 2 {
            for (number, action) in app.actions.iter().enumerate() {
                let level = fit(&action.name.to_lowercase(), &query).max(fit(&app.name.to_lowercase(), &query));
                if level >= 2 {
                    found.push((Hit::Action(at, number), points - 0.5, used(app), 0));
                }
            }
        }
    }
    let name = |hit: &Hit| match hit {
        Hit::App(at) | Hit::Action(at, _) => apps[*at].name.to_lowercase(),
    };
    found.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then(b.1.total_cmp(&a.1))
            .then(b.2.total_cmp(&a.2))
            .then_with(|| name(&a.0).cmp(&name(&b.0)))
            .then_with(|| matches!(a.0, Hit::Action(..)).cmp(&matches!(b.0, Hit::Action(..))))
    });
    found.truncate(MOST);
    found.into_iter().map(|(hit, ..)| hit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Action;

    fn app(id: &str, name: &str, generic: Option<&str>, keywords: &[&str]) -> App {
        App {
            id: id.into(),
            name: name.into(),
            generic: generic.map(Into::into),
            keywords: keywords.iter().map(|word| word.to_string()).collect(),
            exec: vec![id.into()],
            ..App::default()
        }
    }

    fn apps() -> Vec<App> {
        let mut firefox = app("firefox", "Firefox", Some("Web Browser"), &["internet", "www"]);
        firefox.actions = vec![
            Action {
                id: "new-window".into(),
                name: "New Window".into(),
                ..Action::default()
            },
            Action {
                id: "new-private-window".into(),
                name: "New Private Window".into(),
                ..Action::default()
            },
        ];
        vec![
            app("org.gnome.Files", "Files", Some("File Manager"), &["folder"]),
            firefox,
            app("thunar", "Thunar File Manager", None, &[]),
            app("figma-linux", "Figma", None, &[]),
            app("org.telegram.desktop", "Telegram", None, &["chat"]),
        ]
    }

    fn names(apps: &[App], hits: &[Hit]) -> Vec<String> {
        hits.iter()
            .map(|hit| match hit {
                Hit::App(at) => apps[*at].name.clone(),
                Hit::Action(at, number) => format!("{} / {}", apps[*at].name, apps[*at].actions[*number].name),
            })
            .collect()
    }

    #[test]
    fn a_fit_is_whole_start_word_start_or_letters_in_order() {
        assert_eq!(fit("firefox", "firefox"), 4);
        assert_eq!(fit("firefox", "fire"), 3);
        assert_eq!(fit("web browser", "brow"), 2);
        assert_eq!(fit("thunar file manager", "tfm"), 1);
        assert_eq!(fit("telegram", "fox"), 0);
    }

    #[test]
    fn what_fits_best_comes_first_and_the_name_before_the_rest() {
        let apps = apps();
        let none = Launches::default();
        let found = search(&apps, "fi", &none, &[], &[], 0);
        // Files and Figma start with it, Firefox too; Thunar only by a word.
        assert_eq!(names(&apps, &found)[..3], ["Figma", "Files", "Firefox"]);
        assert!(names(&apps, &found).contains(&"Thunar File Manager".to_string()));
        assert_eq!(names(&apps, &search(&apps, "chat", &none, &[], &[], 0)), ["Telegram"]);
        assert_eq!(
            names(&apps, &search(&apps, "nautilus", &none, &[], &[], 0)),
            Vec::<String>::new()
        );
        // By its short id too.
        assert_eq!(
            names(&apps, &search(&apps, "desktop", &none, &[], &[], 0)),
            ["Telegram"]
        );
    }

    #[test]
    fn its_actions_come_just_under_it_and_by_their_own_names() {
        let apps = apps();
        let none = Launches::default();
        assert_eq!(
            names(&apps, &search(&apps, "firefox", &none, &[], &[], 0)),
            ["Firefox", "Firefox / New Window", "Firefox / New Private Window"]
        );
        assert_eq!(
            names(&apps, &search(&apps, "private", &none, &[], &[], 0)),
            ["Firefox / New Private Window"]
        );
    }

    #[test]
    fn used_lately_counts_more_than_used_long_ago() {
        let apps = apps();
        let mut launches = Launches::default();
        let day = 24 * 3600;
        for _ in 0..8 {
            launches.launched("org.gnome.Files", "", 0);
        }
        for _ in 0..3 {
            launches.launched("figma-linux", "", 90 * day);
        }
        // At first Files, used much; three months on, Figma, used lately.
        assert_eq!(names(&apps, &search(&apps, "fi", &launches, &[], &[], 0))[0], "Files");
        assert_eq!(
            names(&apps, &search(&apps, "fi", &launches, &[], &[], 90 * day))[0],
            "Figma"
        );
        let fresh = launches.apps["figma-linux"].now(90 * day);
        assert!((fresh - 3.0).abs() < 1e-9, "{fresh}");
        assert!((launches.apps["org.gnome.Files"].now(14 * day) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn what_was_launched_after_the_same_words_comes_first() {
        let apps = apps();
        let mut launches = Launches::default();
        // Thunar fits "fi" only by a word in its name; launched after it,
        // it comes before those whose names start with it.
        launches.launched("thunar", "fi", 0);
        launches.launched("thunar", " Fi ", 0);
        assert_eq!(
            names(&apps, &search(&apps, "fi", &launches, &[], &[], 0))[0],
            "Thunar File Manager"
        );
        // Other words are not taught by it.
        assert_ne!(
            names(&apps, &search(&apps, "file", &launches, &[], &[], 0))[0],
            "Thunar File Manager"
        );
    }

    #[test]
    fn with_nothing_typed_the_pinned_first_then_the_used_and_the_hidden_never() {
        let apps = apps();
        let mut launches = Launches::default();
        launches.launched("org.telegram.desktop", "", 0);
        let pinned = vec!["thunar".to_string(), "firefox".to_string()];
        let hidden = vec!["figma-linux".to_string()];
        assert_eq!(
            names(&apps, &search(&apps, "", &launches, &pinned, &hidden, 0)),
            ["Thunar File Manager", "Firefox", "Telegram", "Files"]
        );
        assert!(search(&apps, "figma", &launches, &[], &hidden, 0).is_empty());
    }
}
