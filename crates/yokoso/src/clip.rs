//! The clipboard's history: the texts and images copied lately, the newest
//! first, to be put back with a key. What a password manager marks as a secret
//! is never taken in, nor is anything while it is paused. Kept in
//! `$XDG_STATE_HOME/yokoso/clipboard.json` (with image blobs beside it in
//! `clipboard-images/`), its owner's alone, where the config says it outlasts
//! the shell.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use yokoso_ui::{picture::Picture, resample};

use crate::search::fit;

/// A line of an entry shows this many characters at most.
const LINE: usize = 200;
/// An entry is looked through this far for what is typed.
const LOOKED: usize = 2000;
/// And its line this far for the letters typed, in order.
const FITTED: usize = 64;
/// Thumbnail size in pixels for image entries in the launcher.
const THUMB_PX: u32 = 64;

/// Metadata for a stored clipboard image.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ImageMeta {
    pub mime: String,
    /// Filename under `clipboard-images/` when persisted; empty when in-memory only.
    #[serde(default)]
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    /// FNV-1a 64-bit hash of the raw image bytes for deduplication.
    #[serde(default)]
    pub hash: u64,
}

/// One text or image copied.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Entry {
    #[serde(default)]
    pub text: String,
    /// Present when this entry holds an image instead of plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageMeta>,
    /// When, in seconds since the epoch.
    pub at: u64,
    /// Pinned entries stay at the top and survive `clear` and size limits.
    #[serde(default)]
    pub pinned: bool,
    /// Its name while the shell runs: rows and commands go by it.
    #[serde(skip)]
    pub id: u64,
    /// In-memory raw bytes when `keep = false` (not persisted to disk).
    #[serde(skip)]
    pub raw: Option<Vec<u8>>,
    /// Decoded square thumbnail for launcher preview.
    #[serde(skip)]
    pub thumb: Option<Picture>,
}

/// What bounds the history, as the config has it: entries at most, and
/// the bytes of the longest text taken in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub size: usize,
    pub max_bytes: usize,
}

/// The file it is kept in.
#[derive(Default, Deserialize, Serialize)]
struct File {
    entries: Vec<Entry>,
}

#[derive(Default)]
pub struct History {
    /// The newest first.
    pub list: Vec<Entry>,
    /// Nothing copied is taken in while this is on; till the shell starts
    /// again at most.
    pub paused: bool,
    /// Where it is kept, if it is.
    path: Option<PathBuf>,
    /// Changed since it was last written.
    unsaved: bool,
    /// The next entry's id.
    next: u64,
}

/// FNV-1a 64-bit hash for deduplicating copied images.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Decodes raw image bytes into `(width, height, 64x64 cover thumbnail)`.
pub fn decode_thumb(bytes: &[u8]) -> Option<(u32, u32, Picture)> {
    let pic = Picture::decode(bytes).ok()?;
    let (w, h) = (pic.width.max(1), pic.height.max(1));
    let side = THUMB_PX;
    let scale = (side as f32 / w as f32).max(side as f32 / h as f32);
    let sw = ((w as f32 * scale).round() as u32).max(side);
    let sh = ((h as f32 * scale).round() as u32).max(side);
    let x = (sw - side) / 2;
    let y = (sh - side) / 2;
    let thumb = resample::scaled(&pic, (sw, sh), (x, y, side, side)).unwrap_or(pic);
    Some((w, h, thumb))
}

fn image_ext(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "png",
    }
}

fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{bytes} B")
    }
}

impl History {
    /// Where it is kept: `$XDG_STATE_HOME/yokoso/clipboard.json`.
    pub fn path() -> PathBuf {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        state.join("yokoso/clipboard.json")
    }

    /// Directory beside `clipboard.json` holding persisted image blobs.
    pub fn images_dir(&self) -> Option<PathBuf> {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("clipboard-images"))
    }

    /// The history kept at `path`, within `bounds`; an empty one where
    /// there is none, or it is not to be kept.
    pub fn load(path: Option<PathBuf>, bounds: Bounds) -> Self {
        let file: File = path
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let mut history = Self {
            path,
            ..Self::default()
        };
        let img_dir = history.images_dir();
        for mut entry in file.entries {
            if history.list.len() >= bounds.size {
                break;
            }
            if let Some(meta) = &entry.image {
                let Some(dir) = &img_dir else { continue };
                if meta.file.is_empty() || !dir.join(&meta.file).is_file() {
                    continue;
                }
                entry.id = history.next;
                history.next += 1;
                history.list.push(entry);
            } else if history.fits(&entry.text, bounds) {
                entry.id = history.next;
                history.next += 1;
                history.list.push(entry);
            }
        }
        history
    }

    /// Whether `text` is one to keep: something to read, not too long.
    fn fits(&self, text: &str, bounds: Bounds) -> bool {
        !text.trim().is_empty() && text.len() <= bounds.max_bytes
    }

    /// `text` copied at `now`: first in the history, the one it repeats
    /// gone from further down, the oldest going past the bounds. A
    /// `secret` is never taken in. True where the history changed.
    pub fn take(&mut self, text: String, secret: bool, now: u64, bounds: Bounds) -> bool {
        if secret || self.paused || bounds.size == 0 || !self.fits(&text, bounds) {
            return false;
        }
        // The same thing copied again changes nothing if already first in its section.
        if self
            .list
            .first()
            .is_some_and(|first| first.image.is_none() && first.text == text)
        {
            return false;
        }
        let was_pinned = self
            .list
            .iter()
            .find(|e| e.image.is_none() && e.text == text)
            .is_some_and(|e| e.pinned);
        self.list.retain(|entry| entry.image.is_some() || entry.text != text);
        let at = if was_pinned {
            0
        } else {
            self.list.iter().take_while(|e| e.pinned).count()
        };
        self.list.insert(
            at,
            Entry {
                text,
                image: None,
                at: now,
                pinned: was_pinned,
                id: self.next,
                raw: None,
                thumb: None,
            },
        );
        self.next += 1;
        self.trim(bounds.size);
        self.unsaved = true;
        true
    }

    /// Image copied at `now`: deduplicated by content hash, stored on disk
    /// when `keep = true` or in memory otherwise.
    #[allow(clippy::too_many_arguments)]
    pub fn take_image(
        &mut self,
        mime: String,
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        thumb: Picture,
        secret: bool,
        now: u64,
        bounds: Bounds,
    ) -> bool {
        if secret || self.paused || bounds.size == 0 || bytes.is_empty() {
            return false;
        }
        let hash = hash_bytes(&bytes);
        if self
            .list
            .first()
            .is_some_and(|first| first.image.as_ref().is_some_and(|img| img.hash == hash))
        {
            return false;
        }
        let was_pinned = self
            .list
            .iter()
            .find(|e| e.image.as_ref().is_some_and(|img| img.hash == hash))
            .is_some_and(|e| e.pinned);
        self.list
            .retain(|entry| !entry.image.as_ref().is_some_and(|img| img.hash == hash));

        let (file, raw) = if let Some(dir) = self.images_dir() {
            let name = format!("{hash:016x}.{}", image_ext(&mime));
            if write_blob(&dir, &name, &bytes).is_ok() {
                (name, None)
            } else {
                (String::new(), Some(bytes.clone()))
            }
        } else {
            (String::new(), Some(bytes.clone()))
        };

        let at = if was_pinned {
            0
        } else {
            self.list.iter().take_while(|e| e.pinned).count()
        };
        self.list.insert(
            at,
            Entry {
                text: format!("Image {width}\u{d7}{height}"),
                image: Some(ImageMeta {
                    mime,
                    file,
                    width,
                    height,
                    bytes: bytes.len(),
                    hash,
                }),
                at: now,
                pinned: was_pinned,
                id: self.next,
                raw,
                thumb: Some(thumb),
            },
        );
        self.next += 1;
        self.trim(bounds.size);
        self.unsaved = true;
        true
    }

    /// Reads the raw bytes of image entry `id`.
    pub fn image_bytes(&self, id: u64) -> Option<(String, Vec<u8>)> {
        let entry = self.list.iter().find(|e| e.id == id)?;
        let meta = entry.image.as_ref()?;
        if let Some(raw) = &entry.raw {
            return Some((meta.mime.clone(), raw.clone()));
        }
        let dir = self.images_dir()?;
        let data = std::fs::read(dir.join(&meta.file)).ok()?;
        Some((meta.mime.clone(), data))
    }

    /// Sets the decoded thumbnail for image entry `id`.
    pub fn set_thumb(&mut self, id: u64, thumb: Picture) {
        if let Some(entry) = self.list.iter_mut().find(|e| e.id == id) {
            entry.thumb = Some(thumb);
        }
    }

    /// Returns `(id, file_path)` for persisted image entries whose thumbnails
    /// have not been loaded yet.
    pub fn pending_thumbs(&self) -> Vec<(u64, PathBuf)> {
        let Some(dir) = self.images_dir() else {
            return Vec::new();
        };
        self.list
            .iter()
            .filter_map(|e| {
                let meta = e.image.as_ref()?;
                if e.thumb.is_none() && !meta.file.is_empty() {
                    Some((e.id, dir.join(&meta.file)))
                } else {
                    None
                }
            })
            .collect()
    }

    fn delete_blob(&self, entry: &Entry) {
        if let Some(meta) = &entry.image
            && !meta.file.is_empty()
            && let Some(dir) = self.images_dir()
        {
            let _ = std::fs::remove_file(dir.join(&meta.file));
        }
    }

    /// Trims unpinned entries past `size` while keeping pinned ones.
    fn trim(&mut self, size: usize) {
        while self.list.len() > size {
            if let Some(last) = self.list.iter().rposition(|e| !e.pinned) {
                let removed = self.list.remove(last);
                self.delete_blob(&removed);
            } else {
                break;
            }
        }
    }

    /// Toggles pin on `id`, moving pinned entries to the top.
    pub fn pin(&mut self, id: u64) -> bool {
        let Some(pos) = self.list.iter().position(|e| e.id == id) else {
            return false;
        };
        let mut entry = self.list.remove(pos);
        entry.pinned = !entry.pinned;
        let at = if entry.pinned {
            0
        } else {
            self.list.iter().take_while(|e| e.pinned).count()
        };
        self.list.insert(at, entry);
        self.unsaved = true;
        true
    }

    /// The entry `id`, put first: it was copied again from here.
    pub fn first(&mut self, id: u64, now: u64) -> Option<&Entry> {
        let at = self.list.iter().position(|entry| entry.id == id)?;
        let mut entry = self.list.remove(at);
        entry.at = now;
        let to = if entry.pinned {
            0
        } else {
            self.list.iter().take_while(|e| e.pinned).count()
        };
        self.list.insert(to, entry);
        self.unsaved = true;
        self.list.get(to)
    }

    /// The entry `id` forgotten. True where there was one.
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(pos) = self.list.iter().position(|entry| entry.id == id) else {
            return false;
        };
        let removed = self.list.remove(pos);
        self.delete_blob(&removed);
        self.unsaved = true;
        true
    }

    /// All unpinned entries forgotten.
    pub fn clear(&mut self) {
        let before = self.list.len();
        let img_dir = self.images_dir();
        let mut kept = Vec::with_capacity(self.list.len());
        for entry in self.list.drain(..) {
            if entry.pinned {
                kept.push(entry);
            } else if let Some(meta) = &entry.image
                && !meta.file.is_empty()
                && let Some(dir) = &img_dir
            {
                let _ = std::fs::remove_file(dir.join(&meta.file));
            }
        }
        self.list = kept;
        self.unsaved |= self.list.len() != before;
    }

    /// The bounds changed: what is past them goes.
    pub fn bound(&mut self, bounds: Bounds) {
        let before = self.list.len();
        self.list
            .retain(|entry| entry.image.is_some() || entry.text.len() <= bounds.max_bytes);
        self.trim(bounds.size);
        self.unsaved |= self.list.len() != before;
    }

    /// Kept at `path` from now on, or nowhere: the file it was kept in
    /// goes with what it held.
    pub fn keep_at(&mut self, path: Option<PathBuf>) {
        if path == self.path {
            return;
        }
        if let Some(dir) = self.images_dir() {
            let _ = std::fs::remove_dir_all(dir);
        }
        if let Some(old) = self.path.take() {
            let _ = std::fs::remove_file(old);
        }
        self.path = path;
        self.unsaved = self.path.is_some();
    }

    /// Whether there is something to write.
    pub fn unsaved(&self) -> bool {
        self.unsaved && self.path.is_some()
    }

    /// Onto disk if it changed, whole, by one rename, readable by its owner
    /// alone. A failure is said in the log and let be.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.unsaved) {
            return;
        }
        let Some(path) = &self.path else { return };
        if let Err(error) = write(path, &self.list) {
            tracing::warn!(%error, path = %path.display(), "the clipboard's history not kept on disk");
        }
    }

    /// The entries `query` fits, best first, the newer first among equals;
    /// all of them, as they are, for nothing typed.
    pub fn found(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return (0..self.list.len()).collect();
        }
        let mut found: Vec<(usize, u8)> = self
            .list
            .iter()
            .enumerate()
            .filter_map(|(at, entry)| {
                let hay = match &entry.image {
                    Some(meta) => format!("{} {}", entry.text, meta.mime).to_lowercase(),
                    None => entry.text.chars().take(LOOKED).collect::<String>().to_lowercase(),
                };
                let head: String = line(&entry.text)
                    .chars()
                    .take(FITTED)
                    .collect::<String>()
                    .to_lowercase();
                let level = fit(&head, &query);
                let level = if query.split_whitespace().all(|word| hay.contains(word)) {
                    level.max(2)
                } else {
                    level
                };
                (level > 0).then_some((at, level))
            })
            .collect();
        found.sort_by_key(|found| std::cmp::Reverse(found.1));
        found.into_iter().map(|(at, _)| at).collect()
    }
}

fn write_blob(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    std::fs::create_dir_all(dir)?;
    let target = dir.join(name);
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&target)?;
    out.write_all(bytes)
}

/// `list` written to `path` through a file beside it.
fn write(path: &Path, list: &[Entry]) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = File { entries: list.to_vec() };
    let fresh = path.with_extension("json.new");
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&fresh)?;
    out.write_all(serde_json::to_string(&file).unwrap_or_default().as_bytes())?;
    std::fs::rename(&fresh, path)
}

/// What a row shows of `text`: its first line with something on it, the
/// spaces around it gone, cut where it gets long.
pub fn line(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let mut shown: String = first.chars().take(LINE).collect();
    if first.chars().count() > LINE {
        shown.push('…');
    }
    shown
}

/// What a row says under `entry`: how long ago, plus line count or image info.
pub fn about_entry(entry: &Entry, now: u64) -> String {
    if let Some(meta) = &entry.image {
        let fmt = image_ext(&meta.mime).to_uppercase();
        format!("{fmt} · {} · {}", format_bytes(meta.bytes), ago(entry.at, now))
    } else {
        about(&entry.text, entry.at, now)
    }
}

/// What a row says under `text`: how long ago, and how much more of it
/// there is than its line.
pub fn about(text: &str, at: u64, now: u64) -> String {
    let lines = text.lines().filter(|line| !line.trim().is_empty()).count();
    if lines > 1 {
        format!("{} · {lines} lines", ago(at, now))
    } else {
        ago(at, now)
    }
}

/// How long ago `at` was at `now`, in a word or two.
pub fn ago(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at);
    match seconds {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Bounds = Bounds { size: 3, max_bytes: 16 };

    fn texts(history: &History) -> Vec<&str> {
        history.list.iter().map(|entry| entry.text.as_str()).collect()
    }

    #[test]
    fn the_newest_is_first_and_a_repeat_moves_up() {
        let mut history = History::default();
        assert!(history.take("one".into(), false, 1, BOUNDS));
        assert!(history.take("two".into(), false, 2, BOUNDS));
        assert!(history.take("one".into(), false, 3, BOUNDS));
        assert_eq!(texts(&history), ["one", "two"]);
        assert_eq!(history.list[0].at, 3);
        // The same again, right away, is no change.
        assert!(!history.take("one".into(), false, 4, BOUNDS));
    }

    #[test]
    fn the_bounds_hold() {
        let mut history = History::default();
        for (at, text) in ["a", "b", "c", "d"].into_iter().enumerate() {
            history.take(text.into(), false, at as u64, BOUNDS);
        }
        assert_eq!(texts(&history), ["d", "c", "b"]);
        // Too long, and nothing to read: neither is taken.
        assert!(!history.take("x".repeat(17), false, 9, BOUNDS));
        assert!(!history.take(" \n\t".into(), false, 9, BOUNDS));
        assert_eq!(texts(&history), ["d", "c", "b"]);
        history.bound(Bounds { size: 1, max_bytes: 16 });
        assert_eq!(texts(&history), ["d"]);
    }

    #[test]
    fn a_secret_is_never_taken_nor_anything_while_paused() {
        let mut history = History::default();
        assert!(!history.take("hunter2".into(), true, 1, BOUNDS));
        history.paused = true;
        assert!(!history.take("plain".into(), false, 2, BOUNDS));
        history.paused = false;
        assert!(history.take("plain".into(), false, 3, BOUNDS));
        assert_eq!(texts(&history), ["plain"]);
    }

    #[test]
    fn it_comes_back_from_disk_as_it_went() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("yokoso-clip-test-{}", std::process::id()));
        let path = dir.join("clipboard.json");
        let mut history = History::load(Some(path.clone()), BOUNDS);
        assert!(history.list.is_empty());
        history.take("first".into(), false, 10, BOUNDS);
        history.take("second\nline".into(), false, 20, BOUNDS);
        assert!(history.unsaved());
        history.save();
        assert!(!history.unsaved());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let back = History::load(Some(path.clone()), BOUNDS);
        assert_eq!(texts(&back), ["second\nline", "first"]);
        assert_eq!(back.list[1].at, 10);
        // Ids are the run's own, each its own.
        assert_ne!(back.list[0].id, back.list[1].id);
        // Cleared, the file holds nothing; not kept, it is gone.
        history.clear();
        history.save();
        assert!(History::load(Some(path.clone()), BOUNDS).list.is_empty());
        history.keep_at(None);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn image_entries_persist_dedupe_and_clean_up_blobs() {
        let dir = std::env::temp_dir().join(format!("yokoso-clip-img-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("clipboard.json");
        let mut history = History::load(Some(path.clone()), BOUNDS);
        let thumb = Picture::from_rgba(1, 1, vec![255, 0, 0, 255]).unwrap();
        let bytes = vec![137, 80, 78, 71, 1, 2, 3, 4];
        assert!(history.take_image(
            "image/png".into(),
            bytes.clone(),
            100,
            50,
            thumb.clone(),
            false,
            10,
            BOUNDS
        ));
        assert!(!history.take_image("image/png".into(), bytes.clone(), 100, 50, thumb, false, 11, BOUNDS));
        history.save();
        let id = history.list[0].id;
        assert_eq!(history.image_bytes(id), Some(("image/png".into(), bytes.clone())));
        let back = History::load(Some(path.clone()), BOUNDS);
        assert_eq!(back.list.len(), 1);
        assert_eq!(back.list[0].text, "Image 100\u{d7}50");
        assert_eq!(back.image_bytes(back.list[0].id), Some(("image/png".into(), bytes)));
        assert_eq!(back.found("png"), [0]);
        let file = dir
            .join("clipboard-images")
            .join(&history.list[0].image.as_ref().unwrap().file);
        assert!(file.is_file());
        history.remove(id);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn entries_are_removed_and_put_first_by_id() {
        let mut history = History::default();
        history.take("one".into(), false, 1, BOUNDS);
        history.take("two".into(), false, 2, BOUNDS);
        let one = history.list[1].id;
        assert_eq!(
            history.first(one, 5).map(|entry| entry.text.clone()),
            Some("one".into())
        );
        assert_eq!(texts(&history), ["one", "two"]);
        assert!(history.remove(one));
        assert!(!history.remove(one));
        assert_eq!(texts(&history), ["two"]);
    }

    #[test]
    fn what_is_typed_finds_entries() {
        let mut history = History::default();
        let bounds = Bounds {
            size: 9,
            max_bytes: 100,
        };
        history.take("cargo build --release".into(), false, 1, bounds);
        history.take("a note\nabout cargo".into(), false, 2, bounds);
        history.take("nothing alike".into(), false, 3, bounds);
        assert_eq!(history.found(""), [0, 1, 2]);
        assert_eq!(history.found("cargo"), [2, 1]);
        assert!(history.found("zzz").is_empty());
    }

    #[test]
    fn a_row_shows_the_first_line_and_how_long_ago() {
        assert_eq!(line("\n  hello there \nmore"), "hello there");
        assert_eq!(line(&"x".repeat(300)).chars().count(), LINE + 1);
        assert_eq!(ago(100, 130), "Just now");
        assert_eq!(ago(100, 100 + 5 * 60), "5 min ago");
        assert_eq!(ago(100, 100 + 3 * 3600), "3 h ago");
        assert_eq!(ago(100, 100 + 2 * 86_400), "2 d ago");
        assert_eq!(about("a\nb\n\nc", 0, 0), "Just now · 3 lines");
    }
}
