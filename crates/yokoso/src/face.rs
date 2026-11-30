//! Shared look and motion helpers for the lock screen and greeter: circular
//! user avatars, blurred wallpaper backdrops, and staggered entrance curves.

use std::path::{Path, PathBuf};

use yokoso_ui::{Color, Rect, app::Frame, picture::Picture};

use crate::wallpaper::{self, fit};

/// Size in pixels of a cached circular avatar.
const AVATAR_PX: u32 = 160;

/// Cubic ease-out on `t` in 0..=1.
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Staggered entrance for one part: `(alpha, lift_px)` given overall
/// `progress` (0..=1), `delay` and `span` in 0..=1, and maximum `lift`.
pub fn part(progress: f32, delay: f32, span: f32, lift: f32) -> (f32, f32) {
    if progress >= 1.0 {
        return (1.0, 0.0);
    }
    let local = ((progress - delay) / span.max(0.01)).clamp(0.0, 1.0);
    let eased = ease_out(local);
    (eased, lift * (1.0 - eased))
}

/// First one or two uppercase letters of a user name, for a badge when no
/// avatar file is present.
pub fn initials(user: &str) -> String {
    let parts: Vec<&str> = user.split([' ', '.', '_', '-']).filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [a, b, ..] => {
            let mut out = String::new();
            if let Some(c) = a.chars().next() {
                out.extend(c.to_uppercase());
            }
            if let Some(c) = b.chars().next() {
                out.extend(c.to_uppercase());
            }
            out
        }
    }
}

/// Candidate paths for `user`'s avatar image.
fn avatar_paths(user: &str, home: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = home {
        for rel in [
            ".face",
            ".face.webp",
            ".face.png",
            ".face.jpg",
            "pictures/.face.webp",
            "pictures/.face.png",
            "Pictures/.face.webp",
            "Pictures/.face.png",
        ] {
            paths.push(home.join(rel));
        }
    }
    if !user.is_empty() && !user.contains('/') {
        paths.push(PathBuf::from(format!("/etc/yokoso/avatars/{user}")));
        paths.push(PathBuf::from(format!("/var/lib/AccountsService/icons/{user}")));
    }
    paths
}

/// Loads `user`'s avatar into a circular anti-aliased RGBA `Picture`, or
/// `None` if no readable avatar image is found.
pub fn avatar(user: &str, home: Option<&Path>) -> Option<Picture> {
    let path = avatar_paths(user, home).into_iter().find(|p| p.is_file())?;
    let source = fit::Source::read(&path).ok()?;
    let made = fit::make(
        &source,
        (AVATAR_PX, AVATAR_PX),
        fit::Fit::Cover,
        Color([0.0, 0.0, 0.0, 0.0]),
    )
    .ok()?;
    let mut pixels = made.picture.pixels.to_vec();
    let size = AVATAR_PX as f32;
    let center = size * 0.5;
    let radius = center - 1.0;
    for y in 0..AVATAR_PX {
        for x in 0..AVATAR_PX {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (radius - dist + 0.75).clamp(0.0, 1.0);
            if cov < 1.0 {
                let idx = ((y * AVATAR_PX + x) * 4) as usize;
                for ch in &mut pixels[idx..idx + 4] {
                    *ch = (f32::from(*ch) * cov).round() as u8;
                }
            }
        }
    }
    Picture::from_rgba(AVATAR_PX, AVATAR_PX, pixels)
}

/// Per-user background installed at `/etc/yokoso/backgrounds/<user>`, if present.
pub fn user_backdrop(user: &str) -> Option<PathBuf> {
    if user.is_empty() || user.contains('/') {
        return None;
    }
    let path = PathBuf::from(format!("/etc/yokoso/backgrounds/{user}"));
    path.is_file().then_some(path)
}

/// The machine's hostname from `/etc/hostname` or `/proc/sys/kernel/hostname`.
pub fn hostname() -> Option<String> {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .into_iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Draws a 26x13 battery gauge (outline, terminal nub, proportional fill).
pub fn paint_battery(frame: &mut Frame, rect: Rect, level: f32, color: Color) {
    let level = level.clamp(0.0, 1.0);
    let nub_w = 2.0;
    let body_w = (rect.w - nub_w - 1.0).max(4.0);
    let body = Rect::new(rect.x, rect.y, body_w, rect.h);
    let radius = 3.0;
    let stroke = 1.5;
    frame.ring(body, radius, stroke, color);
    let nub_h = (rect.h * 0.42).round().max(4.0);
    let nub = Rect::new(body.right() + 1.0, rect.y + (rect.h - nub_h) / 2.0, nub_w, nub_h);
    frame.fill(nub, 1.0, color);
    let inset = stroke + 1.5;
    let max_w = (body_w - 2.0 * inset).max(0.0);
    let fill_w = (max_w * level).max(2.0_f32.min(max_w));
    let fill_h = (rect.h - 2.0 * inset).max(1.0);
    let fill = Rect::new(body.x + inset, body.y + inset, fill_w, fill_h);
    frame.fill(fill, 1.0, color);
}

/// Loads and blurs a wallpaper at `path` for a background of `size` pixels.
pub fn backdrop(path: &Path, size: (u32, u32), bg: Color) -> Option<Picture> {
    if !path.is_file() || size.0 == 0 || size.1 == 0 {
        return None;
    }
    let source = fit::Source::read(path).ok()?;
    let made = fit::make(&source, size, fit::Fit::Cover, bg).ok()?;
    wallpaper::blur(&made.picture).or(Some(made.picture))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_from_single_or_split_names() {
        assert_eq!(initials("alice"), "AL");
        assert_eq!(initials("john_doe"), "JD");
        assert_eq!(initials("Mary Jane"), "MJ");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn staggered_part_reaches_full_alpha_and_zero_lift() {
        assert_eq!(part(0.0, 0.1, 0.5, 20.0), (0.0, 20.0));
        assert_eq!(part(1.0, 0.1, 0.5, 20.0), (1.0, 0.0));
        let (a, lift) = part(0.35, 0.1, 0.5, 20.0);
        assert!(a > 0.5 && a < 1.0);
        assert!(lift > 0.0 && lift < 10.0);
    }
}
