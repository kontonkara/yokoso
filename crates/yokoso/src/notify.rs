//! The notification server: `org.freedesktop.Notifications` on the session
//! bus, as its specification 1.2 has it. What apps send goes to the shell as
//! notifications; what is done with them (closed, an action, a reply) comes
//! back and goes out as the specification's signals. With the name held by
//! another server, it waits in the queue for it and takes it once let go.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use futures_util::StreamExt;
use yokoso_ui::picture::Picture;
use zbus::{
    Connection, OwnedVariant, Variant,
    fdo::{RequestNameFlags, RequestNameReply},
    object_server::SignalEmitter,
};

use crate::icon_theme::Lookup;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// The action that stands for a reply typed in the notification itself.
const REPLY: &str = "inline-reply";
/// How large pictures are read: twice a toast's, for a sharp one at 2x.
const PICTURE_PIXELS: u32 = 96;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// A notification as the shell has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notification {
    pub id: u32,
    /// The app's name, as it gives it; its desktop entry's, if it says.
    pub app: String,
    pub desktop: String,
    pub summary: String,
    /// Plain text: any markup taken out.
    pub body: String,
    /// The body with bold and links kept, for the toast. Empty when there is
    /// nothing but the plain text.
    pub spans: Vec<Span>,
    /// Clickable `http://` / `https://` URLs extracted from the raw body markup or text.
    pub links: Vec<String>,
    /// A download or a copy, 0 to 100, from the `value` hint.
    pub progress: Option<u8>,
    /// The app's icon, and a picture of its own (a sender's face, a cover).
    pub icon: Option<Picture>,
    pub image: Option<Picture>,
    /// What it named them by, for history kept on disk.
    pub icon_name: String,
    /// Its buttons: key and label; "default" is a click on it, not a button.
    pub actions: Vec<(String, String)>,
    pub default_action: bool,
    /// Room for a reply typed in it, with the words to show in it empty.
    pub reply: Option<String>,
    pub urgency: Urgency,
    /// Not to be kept once gone from sight.
    pub transient: bool,
    /// Stays after an action.
    pub resident: bool,
    /// How long it shows: the server's own, none (until closed), or this.
    pub timeout: Timeout,
    /// It takes the place of one shown before, with the same id.
    pub replaces: bool,
    /// When it came, Unix seconds.
    pub at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timeout {
    #[default]
    Ours,
    Never,
    After(Duration),
}

/// Why it went, as the specification numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Dismissed = 2,
    Asked = 3,
}

/// What apps say.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Notify(Box<Notification>),
    /// An app closed its own.
    Close(u32),
    /// Whether this server holds the name now.
    Serving(bool),
}

/// What the shell did with one, to be told to its app.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Closed(u32, Reason),
    /// An action, with an activation token for the window it opens.
    Invoke(u32, String, Option<String>),
    Reply(u32, String),
}

/// Extracts up to 3 unique `http://` or `https://` URLs from raw notification
/// body text or `<a href="...">` markup.
pub fn extract_links(raw: &str) -> Vec<String> {
    let mut links = Vec::new();
    let push = |out: &mut Vec<String>, candidate: &str| {
        if out.len() >= 3 {
            return;
        }
        let cleaned = trim_url(candidate);
        if (cleaned.starts_with("https://") || cleaned.starts_with("http://"))
            && cleaned.len() > 10
            && !out.iter().any(|existing| existing == cleaned)
        {
            out.push(cleaned.to_owned());
        }
    };

    // First scan HTML `<a ... href="...">` attributes.
    let lower = raw.to_ascii_lowercase();
    let mut scan = 0usize;
    while let Some(pos) = lower[scan..].find("href=") {
        let start = scan + pos + 5;
        let rest = &raw[start..];
        let (url, adv) = if let Some(inner) = rest.strip_prefix('"') {
            match inner.find('"') {
                Some(end) => (&inner[..end], end + 2),
                None => break,
            }
        } else if let Some(inner) = rest.strip_prefix('\'') {
            match inner.find('\'') {
                Some(end) => (&inner[..end], end + 2),
                None => break,
            }
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(rest.len());
            (&rest[..end], end)
        };
        push(&mut links, &url.replace("&amp;", "&"));
        scan = start + adv;
    }

    // Then scan bare `http://` / `https://` URLs in plain text.
    let plain_text = plain(raw);
    for token in plain_text.split_whitespace() {
        let trimmed = token.trim_start_matches(['(', '[', '<', '"', '\'']);
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            push(&mut links, trimmed);
        }
    }
    links
}

fn trim_url(mut url: &str) -> &str {
    loop {
        let before = url;
        url = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '>', '"', '\'']);
        if url.ends_with(')') && url.matches('(').count() < url.matches(')').count() {
            url = &url[..url.len() - 1];
        }
        if url.ends_with(']') && url.matches('[').count() < url.matches(']').count() {
            url = &url[..url.len() - 1];
        }
        if url == before {
            break;
        }
    }
    url
}

/// Formats `url` concisely (host + short path) for a toast action chip.
pub fn link_label(url: &str) -> String {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .trim_end_matches('/');
    let stripped = stripped.strip_prefix("www.").unwrap_or(stripped);
    if stripped.chars().count() <= 26 {
        stripped.to_owned()
    } else {
        let kept: String = stripped.chars().take(25).collect();
        format!("{kept}\u{2026}")
    }
}

/// Payload accepted by `yokoso notify` / `yokoso msg notify`.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CliNotify {
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub urgency: Urgency,
    pub timeout_ms: Option<i32>,
    pub transient: bool,
}

/// Builds a `Notification` from a `yokoso notify` CLI payload.
pub fn from_cli(req: CliNotify, id: u32) -> Notification {
    let mut icons = Lookup::desktop();
    let app = if req.app.trim().is_empty() {
        "yokoso".to_owned()
    } else {
        req.app
    };
    let (icon_name, icon) = resolve_icon(&req.icon, "", &app, &mut icons);
    let links = extract_links(&req.body);
    Notification {
        id,
        app,
        summary: req.summary,
        body: plain(&req.body),
        spans: spans(&req.body),
        links,
        icon,
        icon_name,
        urgency: req.urgency,
        transient: req.transient,
        timeout: match req.timeout_ms {
            None => Timeout::Ours,
            Some(..0) => Timeout::Ours,
            Some(0) => Timeout::Never,
            Some(ms) => Timeout::After(Duration::from_millis(ms as u64)),
        },
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64),
        ..Notification::default()
    }
}

/// A piece of a notification body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Bold(String),
    Link { url: String, label: String },
}

/// The body as spans: `<b>` / `<strong>` stay bold, `<a href>` stays a link,
/// `<br>` is a line break. Other tags are dropped. Empty pieces are left out.
pub fn spans(raw: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut bold = false;
    let mut rest = raw;
    while !rest.is_empty() {
        let Some(start) = rest.find('<') else {
            push_span(&mut out, &decode(rest), bold);
            break;
        };
        push_span(&mut out, &decode(&rest[..start]), bold);
        let Some(end) = rest[start..].find('>') else {
            push_span(&mut out, &decode(&rest[start..]), bold);
            break;
        };
        let tag = rest[start + 1..start + end].trim();
        let lower = tag.to_ascii_lowercase();
        rest = &rest[start + end + 1..];
        if lower.starts_with("br") {
            push_span(&mut out, "\n", false);
        } else if lower == "b" || lower == "strong" {
            bold = true;
        } else if lower == "/b" || lower == "/strong" {
            bold = false;
        } else if lower == "a" || lower.starts_with("a ") {
            let href = href_of(tag);
            let close_at = rest.to_ascii_lowercase().find("</a>");
            let (label_raw, after) = match close_at {
                Some(at) => (&rest[..at], &rest[at + 4..]),
                None => (rest, ""),
            };
            let label = plain(label_raw);
            if let Some(url) = href.filter(|url| url.starts_with("https://") || url.starts_with("http://")) {
                if !label.is_empty() {
                    out.push(Span::Link { url, label });
                }
            } else {
                push_span(&mut out, &label, bold);
            }
            rest = after;
        }
    }
    out
}

fn push_span(out: &mut Vec<Span>, text: &str, bold: bool) {
    if text.is_empty() {
        return;
    }
    match (bold, out.last_mut()) {
        (true, Some(Span::Bold(have))) => have.push_str(text),
        (false, Some(Span::Text(have))) => have.push_str(text),
        (true, _) => out.push(Span::Bold(text.to_owned())),
        (false, _) => out.push(Span::Text(text.to_owned())),
    }
}

fn href_of(tag: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find("href=")?;
    let rest = &tag[at + 5..];
    let url = if let Some(inner) = rest.strip_prefix('"') {
        inner.split('"').next()?
    } else if let Some(inner) = rest.strip_prefix('\'') {
        inner.split('\'').next()?
    } else {
        rest.split_whitespace().next()?
    };
    let url = decode(url);
    (!url.is_empty()).then_some(url)
}

fn decode(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A `value` hint in 0..=100. Anything else is not a bar.
fn progress_of(hints: &HashMap<String, OwnedVariant>) -> Option<u8> {
    let value = hint::<i32>(hints, &["value"])?;
    u8::try_from(value).ok().filter(|value| *value <= 100)
}

/// Text without markup: tags out, the five entities back to their
/// characters, `<br>` a line break.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        match rest[start..].find('>') {
            Some(end) => {
                let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();
                if tag.starts_with("br") {
                    out.push('\n');
                }
                rest = &rest[start + end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    decode(&out).trim().to_owned()
}

/// `image-data` as the specification has it: width, height, bytes a row,
/// alpha or not, bits a sample, samples a pixel, the bytes.
type ImageData = (i32, i32, i32, bool, i32, i32, Vec<u8>);

/// A picture from `image-data`: RGB or RGBA, 8 bits a sample, rows padded.
pub fn image(data: &ImageData) -> Option<Picture> {
    let (width, height, stride, alpha, bits, channels, bytes) = data;
    if *bits != 8 || !matches!((alpha, channels), (true, 4) | (false, 3)) || *width <= 0 || *height <= 0 {
        return None;
    }
    let (width, height, stride, channels) = (*width as usize, *height as usize, *stride as usize, *channels as usize);
    if stride < width * channels || bytes.len() < stride * (height - 1) + width * channels {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        for column in 0..width {
            let at = row * stride + column * channels;
            let a = if channels == 4 { u32::from(bytes[at + 3]) } else { 255 };
            let premultiply = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            pixels.extend([
                premultiply(bytes[at]),
                premultiply(bytes[at + 1]),
                premultiply(bytes[at + 2]),
                a as u8,
            ]);
        }
    }
    let picture = Picture::from_rgba(width as u32, height as u32, pixels)?;
    // Large ones made small as they come: the atlas is for small things.
    let largest = PICTURE_PIXELS;
    if picture.width > largest || picture.height > largest {
        let scale = largest as f32 / picture.width.max(picture.height) as f32;
        let w = ((picture.width as f32 * scale).round() as u32).max(1);
        let h = ((picture.height as f32 * scale).round() as u32).max(1);
        return picture.resized(w, h);
    }
    Some(picture)
}

fn hint<T: TryFrom<Variant<'static>>>(hints: &HashMap<String, OwnedVariant>, keys: &[&str]) -> Option<T> {
    keys.iter().find_map(|key| {
        let value: Variant<'static> = hints.get(*key)?.try_clone().ok()?.into();
        T::try_from(value).ok()
    })
}

/// A picture named by a path, a file URL or an icon name.
fn picture(name: &str, icons: &mut Lookup) -> Option<Picture> {
    if name.is_empty() {
        return None;
    }
    let name = name.strip_prefix("file://").unwrap_or(name);
    let path = icons.find(name, PICTURE_PIXELS, None)?;
    Picture::load(&path, PICTURE_PIXELS)
}

/// The `Icon=` field of `<id>.desktop` in the XDG applications directories.
fn desktop_icon(id: &str) -> Option<String> {
    let id = id.trim().strip_suffix(".desktop").unwrap_or(id.trim());
    if id.is_empty() || id.contains('/') {
        return None;
    }
    let file = format!("{id}.desktop");
    for dir in crate::apps::dirs() {
        let Ok(text) = std::fs::read_to_string(dir.join(&file)) else {
            continue;
        };
        let mut in_entry = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
            } else if in_entry
                && let Some((key, value)) = line.split_once('=')
                && key.trim() == "Icon"
            {
                let icon = value.trim();
                if !icon.is_empty() {
                    return Some(icon.to_owned());
                }
            }
        }
    }
    None
}

/// Resolves a notification's app icon by trying `app_icon`, `desktop` (both
/// directly and via its `.desktop` file's `Icon=` key), and `app` (lowercased
/// and hyphenated). Returns `(resolved_icon_name, picture)`.
pub fn resolve_icon(app_icon: &str, desktop: &str, app: &str, icons: &mut Lookup) -> (String, Option<Picture>) {
    let mut tried = Vec::new();
    let mut push = |candidate: String| {
        if !candidate.is_empty() && !tried.contains(&candidate) {
            tried.push(candidate);
        }
    };
    push(app_icon.trim().to_owned());
    push(desktop.trim().to_owned());
    if let Some(from_desktop) = desktop_icon(desktop) {
        push(from_desktop);
    }
    let lower = app.trim().to_lowercase();
    if !lower.is_empty() {
        let slug = lower.replace(' ', "-");
        push(lower);
        if let Some(from_app) = desktop_icon(&slug) {
            push(from_app);
        }
        push(slug);
    }
    for name in &tried {
        if let Some(pic) = picture(name, icons) {
            return (name.clone(), Some(pic));
        }
    }
    let fallback = if !app_icon.is_empty() {
        app_icon.to_owned()
    } else {
        desktop.to_owned()
    };
    (fallback, None)
}

/// A notification from what `Notify` was given; `id` is the one it gets.
#[allow(clippy::too_many_arguments)]
fn notification(
    id: u32,
    app: &str,
    replaces: bool,
    app_icon: &str,
    summary: &str,
    body: &str,
    actions: &[String],
    hints: &HashMap<String, OwnedVariant>,
    timeout: i32,
    icons: &mut Lookup,
) -> Notification {
    let urgency = match hint::<u8>(hints, &["urgency"]) {
        Some(0) => Urgency::Low,
        Some(2) => Urgency::Critical,
        _ => Urgency::Normal,
    };
    let desktop: String = hint(hints, &["desktop-entry"]).unwrap_or_default();
    let image = hint::<ImageData>(hints, &["image-data", "image_data", "icon_data"])
        .and_then(|data| image(&data))
        .or_else(|| hint::<String>(hints, &["image-path", "image_path"]).and_then(|name| picture(&name, icons)));
    let (icon_name, icon) = resolve_icon(app_icon, &desktop, app, icons);
    let mut pairs = Vec::new();
    let mut default_action = false;
    let mut reply = None;
    for pair in actions.chunks(2) {
        let [key, label] = pair else { continue };
        match key.as_str() {
            "default" => default_action = true,
            REPLY => {
                let placeholder: String = hint(hints, &["x-kde-reply-placeholder-text"]).unwrap_or_default();
                reply = Some(if placeholder.is_empty() {
                    label.clone()
                } else {
                    placeholder
                });
            }
            _ => pairs.push((key.clone(), label.clone())),
        }
    }
    let flag = |key: &str| hint::<bool>(hints, &[key]).unwrap_or(false);
    Notification {
        id,
        app: app.to_owned(),
        desktop,
        summary: plain(summary),
        body: plain(body),
        spans: spans(body),
        links: extract_links(body),
        progress: progress_of(hints),
        icon,
        image,
        icon_name,
        actions: pairs,
        default_action,
        reply,
        urgency,
        transient: flag("transient"),
        resident: flag("resident"),
        timeout: match timeout {
            ..0 => Timeout::Ours,
            0 => Timeout::Never,
            ms => Timeout::After(Duration::from_millis(ms as u64)),
        },
        replaces,
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64),
    }
}

struct Server {
    send: Box<dyn Fn(Said) -> bool + Send + Sync>,
    next: AtomicU32,
    icons: std::sync::Mutex<Lookup>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<&str> {
        vec![
            "actions",
            "body",
            "body-markup",
            "body-hyperlinks",
            "icon-static",
            "persistence",
            "inline-reply",
            "x-kde-reply",
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            self.next.fetch_add(1, Ordering::Relaxed)
        };
        let mut icons = self.icons.lock().expect("not poisoned");
        let made = notification(
            id,
            app_name,
            replaces_id > 0,
            app_icon,
            summary,
            body,
            &actions,
            &hints,
            expire_timeout,
            &mut icons,
        );
        (self.send)(Said::Notify(Box::new(made)));
        id
    }

    fn close_notification(&self, id: u32) {
        (self.send)(Said::Close(id));
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("yokoso", "yokoso", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action_key: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(emitter: &SignalEmitter<'_>, id: u32, token: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_replied(emitter: &SignalEmitter<'_>, id: u32, text: &str) -> zbus::Result<()>;
}

async fn run(
    send: impl Fn(Said) -> bool + Send + Sync + Clone + 'static,
    asks: async_channel::Receiver<Ask>,
) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let server = Server {
        send: Box::new(send.clone()),
        next: AtomicU32::new(1),
        icons: std::sync::Mutex::new(Lookup::desktop()),
    };
    bus.object_server().at(PATH, server).await?;
    // Into the queue: another server keeps it until it lets go.
    let reply = bus
        .request_name_with_flags(NAME, RequestNameFlags::ALLOW_REPLACEMENT)
        .await?;
    let mut serving = reply == RequestNameReply::PrimaryOwner || reply == RequestNameReply::AlreadyOwner;
    tracing::info!(serving, "notifications");
    if !send(Said::Serving(serving)) {
        return Ok(());
    }
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut wakes = futures_util::stream::select_all([
        dbus.receive_name_acquired()
            .await?
            .map(move |signal| {
                Wake::Serving(
                    signal
                        .args()
                        .is_ok_and(|args| args.name().as_str() == NAME)
                        .then_some(true),
                )
            })
            .boxed(),
        dbus.receive_name_lost()
            .await?
            .map(move |signal| {
                Wake::Serving(
                    signal
                        .args()
                        .is_ok_and(|args| args.name().as_str() == NAME)
                        .then_some(false),
                )
            })
            .boxed(),
        asks.map(Wake::Ask).boxed(),
    ]);
    let emitter = SignalEmitter::new(&bus, PATH)?;
    while let Some(wake) = wakes.next().await {
        match wake {
            Wake::Serving(Some(now)) if now != serving => {
                serving = now;
                tracing::info!(serving, "notifications");
                if !send(Said::Serving(serving)) {
                    return Ok(());
                }
            }
            Wake::Serving(_) => {}
            Wake::Ask(ask) => {
                let said = match ask {
                    Ask::Closed(id, reason) => Server::notification_closed(&emitter, id, reason as u32).await,
                    Ask::Invoke(id, key, token) => {
                        if let Some(token) = token {
                            let _ = Server::activation_token(&emitter, id, &token).await;
                        }
                        Server::action_invoked(&emitter, id, &key).await
                    }
                    Ask::Reply(id, text) => Server::notification_replied(&emitter, id, &text).await,
                };
                if let Err(error) = said {
                    tracing::warn!(%error, "notifications: a signal did not go out");
                }
            }
        }
    }
    Ok(())
}

/// What wakes the server's thread: the name gained or lost, or the shell
/// asking.
enum Wake {
    Serving(Option<bool>),
    Ask(Ask),
}

/// The server on a thread of its own: `send` hears what apps say; what is
/// sent on the returned channel goes back to them. Without a session bus it
/// tries again a while later.
pub fn listen(send: impl Fn(Said) -> bool + Send + Sync + Clone + 'static) -> async_channel::Sender<Ask> {
    let (asks, heard) = async_channel::unbounded();
    let spawned = std::thread::Builder::new().name("notifications".into()).spawn(move || {
        loop {
            match zbus::block_on(run(send.clone(), heard.clone())) {
                Ok(()) => return,
                Err(error) => tracing::warn!(%error, "no notification server"),
            }
            if !send(Said::Serving(false)) {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for notifications");
    }
    asks
}

/// Sends a notification as an app would, on a thread of its own: the
/// settings window's test, from `app`.
pub fn send(app: String, summary: String, body: String) {
    let spawned = std::thread::Builder::new().name("notify-send".into()).spawn(move || {
        let sent = zbus::block_on(async {
            let bus = Connection::session().await?;
            let hints: std::collections::HashMap<&str, zbus::Variant<'_>> = std::collections::HashMap::new();
            bus.call_method(
                Some(NAME),
                PATH,
                Some(NAME),
                "Notify",
                &(
                    app.as_str(),
                    0u32,
                    "",
                    summary.as_str(),
                    body.as_str(),
                    Vec::<&str>::new(),
                    hints,
                    -1i32,
                ),
            )
            .await
            .map(|_| ())
        });
        if let Err(error) = sent {
            tracing::warn!(%error, "test notification not sent");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for a test notification");
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_comes_out_as_plain_text() {
        assert_eq!(plain("<b>Bold</b> and <i>it</i>"), "Bold and it");
        assert_eq!(plain("a<br/>b"), "a\nb");
        assert_eq!(plain("Tom &amp; Jerry &lt;3"), "Tom & Jerry <3");
        assert_eq!(plain("<a href=\"x\">link</a>"), "link");
        assert_eq!(plain("2 < 3"), "2 < 3", "a lone bracket stays");
    }

    #[test]
    fn image_data_of_rows_with_room_turns_into_rgba() {
        // 2 by 1, RGB, rows of 8 bytes: red, then green.
        let data = (2, 1, 8, false, 8, 3, vec![255, 0, 0, 0, 255, 0, 9, 9]);
        let picture = image(&data).unwrap();
        assert_eq!(*picture.pixels, vec![255, 0, 0, 255, 0, 255, 0, 255]);
        // Half-transparent white, RGBA: premultiplied.
        let data = (1, 1, 4, true, 8, 4, vec![255, 255, 255, 128]);
        assert_eq!(*image(&data).unwrap().pixels, vec![128, 128, 128, 128]);
        assert!(image(&(2, 2, 6, false, 8, 3, vec![0; 6])).is_none(), "short of bytes");
    }

    #[test]
    fn actions_and_hints_make_a_notification() {
        let mut icons = Lookup::new(Vec::new(), Some("none".into()));
        let actions: Vec<String> = ["default", "Open", "mark", "Mark as read", REPLY, "Reply"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let hints = HashMap::from([
            ("urgency".to_owned(), OwnedVariant::from(2u8)),
            ("transient".to_owned(), OwnedVariant::from(true)),
        ]);
        let made = notification(
            7,
            "Chat",
            false,
            "",
            "<b>Ann</b>",
            "hi &amp; bye",
            &actions,
            &hints,
            0,
            &mut icons,
        );
        assert_eq!((made.summary.as_str(), made.body.as_str()), ("Ann", "hi & bye"));
        assert_eq!(made.spans, vec![Span::Text("hi & bye".into())]);
        assert!(made.default_action);
        assert_eq!(made.actions, [("mark".to_owned(), "Mark as read".to_owned())]);
        assert_eq!(made.reply.as_deref(), Some("Reply"));
        assert_eq!(made.urgency, Urgency::Critical);
        assert!(made.transient && !made.resident);
        assert_eq!(made.timeout, Timeout::Never);
        let quick = notification(8, "", false, "", "", "", &[], &HashMap::new(), 1500, &mut icons);
        assert_eq!(quick.timeout, Timeout::After(Duration::from_millis(1500)));
        assert_eq!(quick.urgency, Urgency::Normal);
        let hints = HashMap::from([("value".to_owned(), OwnedVariant::from(40i32))]);
        let fetching = notification(9, "Files", false, "", "Copy", "Photos", &[], &hints, -1, &mut icons);
        assert_eq!(fetching.progress, Some(40));
        assert_eq!(
            spans(r#"See <a href="https://example.org/a">the note</a>."#),
            vec![
                Span::Text("See ".into()),
                Span::Link {
                    url: "https://example.org/a".into(),
                    label: "the note".into(),
                },
                Span::Text(".".into()),
            ]
        );
    }

    #[test]
    fn extracts_html_and_plain_http_links_safely() {
        let raw = r#"Release <a href="https://github.com/kontonkara/yokoso/releases?a=1&amp;b=2">notes</a> and see (https://example.org/docs/foo_(bar)). Ignore javascript:alert(1)."#;
        assert_eq!(
            extract_links(raw),
            vec![
                "https://github.com/kontonkara/yokoso/releases?a=1&b=2".to_owned(),
                "https://example.org/docs/foo_(bar)".to_owned(),
            ]
        );
        assert_eq!(link_label("https://www.example.org/docs/"), "example.org/docs");
    }
}
