//! The launcher: in the middle of a screen, growing out of its search
//! line; what is typed finds applications, best first; Return or a click
//! starts the one chosen in a scope of its own and closes it. The arrows,
//! pages, Return and Escape are its own; the rest goes to the search.

use std::collections::HashMap;

use yokoso_ui::{
    Rect,
    app::{Frame, View},
    el::{Align, Edges, El, Ink, Size, Type},
    input::{Input, KeyState, Keysym},
    picture::Picture,
    text::Text,
    theme::Theme,
};

use crate::{
    apps::{self, App},
    icon_theme::Lookup,
    launch,
    panel::Panel,
    search::{self, Hit, Launches},
};

/// Its width, a row's height, the rows in sight, and the search line.
const WIDTH: f32 = 600.0;
const ROW: f32 = 48.0;
const ROWS: usize = 8;
const SEARCH: f32 = 56.0;
const PAD: f32 = 8.0;
/// Icons are drawn this many pixels across.
const ICON: u32 = 32;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Typed(String),
    Pick(usize),
}

/// What an input came to.
#[derive(Debug, PartialEq)]
pub enum Done {
    Nothing,
    Redraw,
    Close,
}

#[derive(Default)]
pub struct Launcher {
    pub panel: Panel<Msg>,
    apps: apps::Apps,
    icon_theme: Option<Lookup>,
    icons: HashMap<String, Option<Picture>>,
    launches: Launches,
    pub query: String,
    hits: Vec<Hit>,
    pub chosen: usize,
    stale: bool,
    /// The search takes the keys once it is laid out.
    focus_search: bool,
    /// The screen's size it was last laid out for.
    view: (f32, f32),
    /// What runs a terminal application, as the config has it.
    pub terminal: String,
}

/// Seconds since the epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Launcher {
    /// Where it opens on a screen `width` by `height`: its search line,
    /// and all of it, a little above the middle.
    fn rects(width: f32, height: f32) -> (Rect, Rect) {
        let tall = SEARCH + ROWS as f32 * ROW + 2.0 * PAD;
        let x = ((width - WIDTH) / 2.0).max(0.0);
        let y = ((height - tall) * 0.4).max(0.0);
        (
            Rect::new(x, y, WIDTH.min(width), SEARCH),
            Rect::new(x, y, WIDTH.min(width), tall),
        )
    }

    /// Opens with `text` typed, on a screen `size` across and down.
    pub fn open(&mut self, size: (f32, f32), text: &str) {
        self.view = size;
        self.launches = Launches::load();
        self.query = text.to_owned();
        self.find();
        self.focus_search = true;
        if !self.panel.open {
            let (button, to) = Self::rects(size.0, size.1);
            self.panel.toggle(button, to);
        }
        self.stale = true;
    }

    /// Closes back into its search line.
    pub fn close(&mut self) {
        if self.panel.open {
            let (button, to) = Self::rects(self.view.0, self.view.1);
            self.panel.toggle(button, to);
        }
    }

    /// The hits for what is typed now, the first chosen.
    fn find(&mut self) {
        self.hits = search::search(self.apps.now(), &self.query, &self.launches, &[], &[], now());
        self.chosen = 0;
    }

    /// The hit `at`: its app, its action if any.
    fn hit(&self, at: usize) -> Option<(&App, Option<usize>)> {
        let apps = self.apps_now();
        match *self.hits.get(at)? {
            Hit::App(app) => Some((apps.get(app)?, None)),
            Hit::Action(app, action) => Some((apps.get(app)?, Some(action))),
        }
    }

    /// The applications as last read: reading them anew is for a search.
    fn apps_now(&self) -> &[App] {
        self.apps.last()
    }

    /// Starts the hit `at`, keeps that it was, after what was typed.
    fn start(&mut self, at: usize) {
        let Some((app, action)) = self.hit(at) else { return };
        let terminal = launch::terminal(&self.terminal, self.apps_now());
        match launch::start(app, action, &terminal, None) {
            Ok(()) => {
                let id = app.id.clone();
                self.launches.launched(&id, &self.query, now());
                self.launches.save();
            }
            Err(error) => tracing::warn!(%error, "not started"),
        }
    }

    /// An icon by name or path, read once.
    fn icon(&mut self, name: &str) -> Option<Picture> {
        if let Some(known) = self.icons.get(name) {
            return known.clone();
        }
        let path = if name.starts_with('/') {
            Some(std::path::PathBuf::from(name))
        } else {
            self.icon_theme
                .get_or_insert_with(Lookup::desktop)
                .find(name, ICON, None)
        };
        let picture = path.and_then(|path| Picture::load(&path, ICON * 2));
        self.icons.insert(name.to_owned(), picture.clone());
        picture
    }

    /// Its content: the search, and a row for each hit.
    fn view(&mut self, theme: &Theme) -> El<Msg> {
        let rows: Vec<(Option<Picture>, String, Option<String>)> = (0..self.hits.len())
            .map(|at| {
                let Some((app, action)) = self.hit(at) else {
                    return (None, String::new(), None);
                };
                let (name, sub, icon) = match action.and_then(|number| app.actions.get(number)) {
                    Some(action) => (action.name.clone(), Some(app.name.clone()), action.icon.clone()),
                    None => (
                        app.name.clone(),
                        app.generic.clone().or_else(|| app.comment.clone()),
                        app.icon.clone(),
                    ),
                };
                (icon, name, sub)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(icon, name, sub)| (icon.and_then(|icon| self.icon(&icon)), name, sub))
            .collect();
        let rows = std::rc::Rc::new(rows);
        let icon_size = ICON as f32;
        let row = move |at: usize| {
            let (picture, name, sub) = &rows[at];
            let icon = match picture {
                Some(picture) => El::picture(picture.clone()),
                None => El::icon("apps").ink(Ink::OnSurfaceVariant),
            }
            .width(Size::Fixed(icon_size))
            .height(Size::Fixed(icon_size));
            let mut words = vec![El::text(name, Type::Body).ellipsis().width(Size::Fill(1.0))];
            if let Some(sub) = sub {
                words.push(
                    El::text(sub, Type::Small)
                        .ink(Ink::OnSurfaceVariant)
                        .ellipsis()
                        .width(Size::Fill(1.0)),
                );
            }
            El::row(12.0, vec![icon, El::column(2.0, words).width(Size::Fill(1.0))])
                .align(Align::Center)
                .padding(Edges::xy(12.0, 0.0))
                .width(Size::Fill(1.0))
        };
        let list = El::list(self.hits.len(), ROW, row)
            .choosing(Some(self.chosen), Msg::Pick, Msg::Pick)
            .empty("Nothing found")
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROWS as f32 * ROW))
            .key("hits");
        let search = El::field(self.query.clone(), "Search", Some(Msg::Typed))
            .width(Size::Fill(1.0))
            .key("search");
        let _ = theme;
        El::column(PAD, vec![search, list])
            .padding(Edges::all(PAD))
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
    }

    /// Input on its surface. The arrows and pages move the choice, Return
    /// starts it, Escape and a press off it close it; the rest is typed.
    pub fn input(&mut self, input: &Input) -> Done {
        if let Input::Key(key) = input
            && key.state != KeyState::Released
        {
            let last = self.hits.len().saturating_sub(1);
            let to = match key.keysym {
                Keysym::Down => Some((self.chosen + 1).min(last)),
                Keysym::Up => Some(self.chosen.saturating_sub(1)),
                Keysym::Page_Down => Some((self.chosen + ROWS).min(last)),
                Keysym::Page_Up => Some(self.chosen.saturating_sub(ROWS)),
                Keysym::Return | Keysym::KP_Enter => {
                    let at = self.chosen;
                    self.start(at);
                    return Done::Close;
                }
                Keysym::Escape => return Done::Close,
                _ => None,
            };
            if let Some(to) = to {
                self.chosen = to;
                self.stale = true;
                return Done::Redraw;
            }
        }
        if let Input::Press { x, y, .. } = input
            && !self.panel.shape().contains(*x, *y)
        {
            return Done::Close;
        }
        let response = self.panel.tree.input(input);
        let mut done = if response.redraw { Done::Redraw } else { Done::Nothing };
        for message in response.messages {
            match message {
                Msg::Typed(text) => {
                    self.query = text;
                    self.find();
                    self.stale = true;
                    done = Done::Redraw;
                }
                Msg::Pick(at) => {
                    self.start(at);
                    return Done::Close;
                }
            }
        }
        done
    }

    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        self.panel.update(dt, now, theme)
    }

    pub fn wake(&self) -> Option<std::time::Duration> {
        self.panel.wake()
    }

    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme) {
        self.view = (view.width, view.height);
        if self.stale {
            let content = self.view(theme);
            self.panel.set(content);
            self.stale = false;
        }
        self.panel.layout(view, text, theme);
        if self.focus_search && self.panel.tree.rect_of("search").is_some() {
            self.panel.tree.focus_key("search");
            self.focus_search = false;
        }
    }

    pub fn render(&self, frame: &mut Frame, theme: &Theme) {
        self.panel.render(frame, theme);
    }

    /// What `msg dump` says of it.
    pub fn dump(&self) -> serde_json::Value {
        let hits: Vec<String> = (0..self.hits.len())
            .filter_map(|at| self.hit(at))
            .map(|(app, action)| match action {
                Some(number) => format!("{}/{}", app.id, app.actions[number].id),
                None => app.id.clone(),
            })
            .collect();
        let shape = self.panel.shape();
        serde_json::json!({
            "open": self.panel.open,
            "query": self.query,
            "chosen": self.chosen,
            "hits": hits,
            "shape": [shape.x, shape.y, shape.w, shape.h],
            "search": self.panel.tree.rect_of("search").map(|r| [r.x, r.y, r.w, r.h]),
        })
    }
}
