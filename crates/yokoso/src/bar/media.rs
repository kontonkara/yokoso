//! The media part and its player popup: there while a player has a track.
//! A click opens the player card (cover art, seek slider, player switcher,
//! shuffle/repeat); right-click plays or pauses; the middle button goes to
//! the next track.

use std::time::Instant;

use yokoso_ui::{
    el::{Align, CardStyle, Edges, El, Ink, Size, Type},
    picture::Picture,
    resample,
    theme::Theme,
};

use super::Msg;
use crate::mpris::{LoopStatus, Playing};

/// Titles longer than this many characters are cut, so the bar keeps room.
const LONGEST: usize = 32;

/// Width of the media player popup in logical pixels.
pub const WIDTH: f32 = 340.0;

/// Cover art thumbnail size in logical pixels (decoded at 2x for crisp HiDPI).
const ART_BOX: f32 = 64.0;
const ART_PX: u32 = 128;

/// `text` cut to `LONGEST` characters, an ellipsis where it was.
pub fn cut(text: &str) -> String {
    if text.chars().count() <= LONGEST {
        return text.to_owned();
    }
    let kept: String = text.chars().take(LONGEST - 1).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// What it says on resting.
pub fn about(player: &Playing) -> String {
    let track = match (player.artist.is_empty(), player.title.is_empty()) {
        (false, false) => format!("{} \u{2014} {}", player.artist, player.title),
        (true, false) => player.title.clone(),
        (false, true) => player.artist.clone(),
        (true, true) => "Something".into(),
    };
    let state = if player.playing { "" } else { ", paused" };
    if player.identity.is_empty() {
        format!("{track}{state}")
    } else {
        format!("{track} \u{b7} {}{state}", player.identity)
    }
}

/// Formats microseconds as `m:ss` (or `h:mm:ss` when at least an hour).
pub fn format_time(us: i64) -> String {
    let total = (us.max(0) / 1_000_000) as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Decodes a `file://` URL (percent-decoded) into a local path.
pub fn file_url_path(url: &str) -> Option<String> {
    let raw = url.strip_prefix("file://")?;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Decodes local (`file://`) or remote (`http(s)://`) cover art on a worker
/// thread and sends the square thumbnail.
pub fn load_art(url: String, send: impl Fn(String, Option<Picture>) + Send + 'static) {
    let remote = url.starts_with("https://") || url.starts_with("http://");
    let local = if remote { None } else { file_url_path(&url) };
    if !remote && local.is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("media-art".into()).spawn(move || {
        let bytes = if let Some(path) = local {
            std::fs::read(&path).ok()
        } else {
            std::process::Command::new("curl")
                .args(["-fsSL", "--max-time", "5", "--max-filesize", "2097152", &url])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| out.stdout)
        };
        let picture = bytes.and_then(|bytes| Picture::decode(&bytes).ok()).and_then(|pic| {
            let side = ART_PX;
            let (w, h) = (pic.width.max(1), pic.height.max(1));
            let scale = (side as f32 / w as f32).max(side as f32 / h as f32);
            let sw = ((w as f32 * scale).round() as u32).max(side);
            let sh = ((h as f32 * scale).round() as u32).max(side);
            let x = (sw - side) / 2;
            let y = (sh - side) / 2;
            resample::scaled(&pic, (sw, sh), (x, y, side, side)).or(Some(pic))
        });
        send(url, picture);
    });
}

/// Popup dimensions for the current player list and active player.
pub fn popup_size(players_count: usize, has_length: bool) -> (f32, f32) {
    let mut height = 172.0;
    if players_count > 1 {
        height += 40.0;
    }
    if has_length {
        height += 56.0;
    }
    (WIDTH, height)
}

/// The bar part; None with nothing playing or paused.
pub fn view(player: Option<&Playing>, open: bool, theme: &Theme, pad: Edges) -> Option<El<Msg>> {
    let player = player?;
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.6));
    let (icon, ink) = if player.playing {
        ("music", Ink::Primary)
    } else {
        ("pause", faint)
    };
    let title = if player.title.is_empty() {
        &player.identity
    } else {
        &player.title
    };
    let text_ink = if player.playing { Ink::OnSurface } else { faint };
    let mut part = El::press(
        6.0,
        vec![El::icon(icon).ink(ink), El::text(cut(title), Type::Body).ink(text_ink)],
        Some(Msg::MediaPopup),
    )
    .selected(open)
    .on_secondary(Msg::PlayPause)
    .on_scroll(|steps| if steps > 0.0 { Msg::PrevTrack } else { Msg::NextTrack });
    if player.can_next {
        part = part.on_middle(Msg::NextTrack);
    }
    Some(
        part.key("media")
            .padding(pad)
            .height(Size::Fill(1.0))
            .tooltip(about(player)),
    )
}

/// The media player popup card.
pub fn popup_view(
    players: &[Playing],
    active: &Playing,
    art: Option<&Picture>,
    now: Instant,
    theme: &Theme,
) -> El<Msg> {
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.62));
    let dimmer = Ink::Own(theme.colors.on_surface.alpha(0.32));
    let mut rows: Vec<El<Msg>> = Vec::new();

    // Player switcher when multiple MPRIS players are active.
    if players.len() > 1 {
        let tabs: Vec<El<Msg>> = players
            .iter()
            .map(|p| {
                let label = if p.identity.is_empty() { &p.name } else { &p.identity };
                let selected = p.name == active.name;
                El::press(
                    4.0,
                    vec![
                        El::icon(if p.playing { "music" } else { "pause" }).ink(if selected {
                            Ink::Primary
                        } else {
                            faint
                        }),
                        El::text(label, Type::Label)
                            .ellipsis()
                            .ink(if selected { Ink::OnSurface } else { faint }),
                    ],
                    Some(Msg::MediaSelect(p.name.clone())),
                )
                .pill()
                .selected(selected)
                .padding(Edges {
                    left: 10.0,
                    right: 10.0,
                    top: 4.0,
                    bottom: 4.0,
                })
                .key(format!("player:{}", p.name))
            })
            .collect();
        rows.push(El::row(6.0, tabs).align(Align::Center));
    }

    // Cover art + track title/artist/album.
    let cover = match art {
        Some(pic) => El::picture(pic.clone())
            .width(Size::Fixed(ART_BOX))
            .height(Size::Fixed(ART_BOX)),
        None => El::card(
            CardStyle::Filled,
            None,
            0.0,
            vec![
                El::spacer(),
                El::row(0.0, vec![El::spacer(), El::icon("music").ink(faint), El::spacer()]),
                El::spacer(),
            ],
        )
        .padding(Edges::all(0.0))
        .width(Size::Fixed(ART_BOX))
        .height(Size::Fixed(ART_BOX)),
    };

    let title_text = if active.title.is_empty() {
        if active.identity.is_empty() {
            "Nothing playing"
        } else {
            &active.identity
        }
    } else {
        &active.title
    };
    let album = if active.album.eq_ignore_ascii_case(&active.title) {
        ""
    } else {
        active.album.as_str()
    };
    let subtitle = match (active.artist.is_empty(), album.is_empty()) {
        (false, false) => format!("{} \u{b7} {album}", active.artist),
        (false, true) => active.artist.clone(),
        (true, false) => album.to_owned(),
        (true, true) => String::new(),
    };
    let mut info = Vec::new();
    if players.len() <= 1 && !active.identity.is_empty() && !active.title.is_empty() {
        info.push(El::text(&active.identity, Type::Label).ink(faint).ellipsis());
    }
    info.push(El::text(title_text, Type::Title).ink(Ink::OnSurface).ellipsis());
    if !subtitle.is_empty() {
        info.push(El::text(subtitle, Type::Body).ink(faint).ellipsis());
    }
    rows.push(El::row(12.0, vec![cover, El::column(3.0, info).width(Size::Fill(1.0))]).align(Align::Center));

    // Seek slider and elapsed/total timestamps when length is known.
    if let Some(length_us) = active.length_us.filter(|&len| len > 0) {
        let pos_us = active.position_at_time(now).unwrap_or(0);
        let max_s = (length_us as f32 / 1_000_000.0).max(1.0);
        let cur_s = (pos_us as f32 / 1_000_000.0).clamp(0.0, max_s);
        let on_seek = active
            .can_seek
            .then_some(|secs: f32| Msg::MediaSeek((secs as f64 * 1_000_000.0).round() as i64));
        let slider = El::slider(cur_s, 0.0, max_s, 1.0, on_seek)
            .width(Size::Fill(1.0))
            .key("media-seek");
        let times = El::row(
            0.0,
            vec![
                El::text(format_time(pos_us), Type::Label).ink(faint),
                El::spacer(),
                El::text(format_time(length_us), Type::Label).ink(faint),
            ],
        );
        rows.push(El::column(4.0, vec![slider, times]));
    }

    // Transport controls: Shuffle, Previous, Play/Pause, Next, Repeat.
    let mut controls: Vec<El<Msg>> = Vec::new();
    if let Some(shuffle) = active.shuffle {
        controls.push(
            El::press(
                0.0,
                vec![El::icon("shuffle").ink(if shuffle { Ink::Primary } else { faint })],
                Some(Msg::MediaShuffle),
            )
            .pill()
            .selected(shuffle)
            .width(Size::Fixed(34.0))
            .height(Size::Fixed(34.0))
            .key("media-shuffle")
            .tooltip(if shuffle { "Shuffle: on" } else { "Shuffle: off" }),
        );
    }
    controls.push(
        El::press(
            0.0,
            vec![El::icon("skip-back").ink(if active.can_prev { Ink::OnSurface } else { dimmer })],
            active.can_prev.then_some(Msg::PrevTrack),
        )
        .pill()
        .width(Size::Fixed(36.0))
        .height(Size::Fixed(36.0))
        .key("media-prev")
        .tooltip("Previous"),
    );
    controls.push(
        El::press(
            0.0,
            vec![El::icon(if active.playing { "pause" } else { "play" }).ink(Ink::Primary)],
            Some(Msg::PlayPause),
        )
        .pill()
        .selected(true)
        .width(Size::Fixed(44.0))
        .height(Size::Fixed(44.0))
        .key("media-play-pause")
        .tooltip(if active.playing { "Pause" } else { "Play" }),
    );
    controls.push(
        El::press(
            0.0,
            vec![El::icon("skip-forward").ink(if active.can_next { Ink::OnSurface } else { dimmer })],
            active.can_next.then_some(Msg::NextTrack),
        )
        .pill()
        .width(Size::Fixed(36.0))
        .height(Size::Fixed(36.0))
        .key("media-next")
        .tooltip("Next"),
    );
    if let Some(loop_status) = active.loop_status {
        let on = loop_status != LoopStatus::None;
        let icon = if loop_status == LoopStatus::Track {
            "repeat-one"
        } else {
            "repeat"
        };
        let tip = match loop_status {
            LoopStatus::None => "Repeat: off",
            LoopStatus::Playlist => "Repeat: playlist",
            LoopStatus::Track => "Repeat: track",
        };
        controls.push(
            El::press(
                0.0,
                vec![El::icon(icon).ink(if on { Ink::Primary } else { faint })],
                Some(Msg::MediaLoop),
            )
            .pill()
            .selected(on)
            .width(Size::Fixed(34.0))
            .height(Size::Fixed(34.0))
            .key("media-loop")
            .tooltip(tip),
        );
    }

    rows.push(
        El::row(
            0.0,
            vec![El::spacer(), El::row(8.0, controls).align(Align::Center), El::spacer()],
        )
        .align(Align::Center),
    );

    El::column(12.0, rows).padding(Edges::all(16.0)).width(Size::Fill(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_are_cut_and_the_track_is_named_in_full_on_resting() {
        assert_eq!(cut("Short"), "Short");
        let long = "A very long title of a song that goes on and on";
        assert_eq!(cut(long).chars().count(), LONGEST);
        assert!(cut(long).ends_with('\u{2026}'));
        let player = Playing {
            identity: "mpv".into(),
            title: "Song".into(),
            artist: "Band".into(),
            playing: false,
            ..Playing::default()
        };
        assert_eq!(about(&player), "Band \u{2014} Song \u{b7} mpv, paused");
    }

    #[test]
    fn format_time_and_file_urls_work() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(65_000_000), "1:05");
        assert_eq!(format_time(3_661_000_000), "1:01:01");
        assert_eq!(
            file_url_path("file:///home/alex/My%20Music/cover.jpg").as_deref(),
            Some("/home/alex/My Music/cover.jpg")
        );
        assert_eq!(file_url_path("https://example.com/a.jpg"), None);
    }
}
