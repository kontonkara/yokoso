//! Privacy: who records or casts the screen now. Active microphone, camera,
//! and screen-sharing indicators appear in the error accent (dimmed when the
//! microphone is muted) and hide completely when nothing is active.
//! Clicking the mic/camera indicator mutes or unmutes the microphone, scrolling
//! adjusts mic gain, and middle-clicking opens the configured command or the
//! sound mixer. Clicking a PipeWire screen-sharing indicator stops the cast.

use yokoso_ui::{
    el::{Align, Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;
use crate::pw::Use;

/// Tooltip text for active microphone and camera streams.
pub fn about_media(using: &[Use], muted: bool) -> String {
    let mut said = Vec::new();
    let apps: Vec<&str> = using
        .iter()
        .filter_map(|used| match used {
            Use::Microphone(app) => Some(app.as_str()),
            Use::Camera(_) => None,
        })
        .collect();
    if !apps.is_empty() {
        let state = if muted { ", muted" } else { "" };
        said.push(format!("Microphone{state}: {}", apps.join(", ")));
    }
    let cameras: Vec<&str> = using
        .iter()
        .filter_map(|used| match used {
            Use::Camera(name) => Some(name.as_str()),
            Use::Microphone(_) => None,
        })
        .collect();
    if !cameras.is_empty() {
        said.push(format!("Camera: {}", cameras.join(", ")));
    }
    if !apps.is_empty() {
        said.push(if muted { "Click to unmute" } else { "Click to mute" }.into());
    }
    said.join(" \u{b7} ")
}

/// Tooltip text for active screen-sharing casts.
pub fn about_casts(descriptions: &[String], stoppable: bool) -> String {
    let what = if descriptions.is_empty() {
        "Screen shared".into()
    } else {
        format!("Screen shared: {}", descriptions.join(", "))
    };
    if stoppable {
        format!("{what} \u{b7} Click to stop")
    } else {
        what
    }
}

/// Summary of active niri screencasts for the privacy bar indicator.
pub struct CastInfo {
    pub active: usize,
    pub stoppable: bool,
    pub descriptions: Vec<String>,
}

/// The privacy bar part; `None` while nothing records or casts.
pub fn view(
    using: &[Use],
    casts: &CastInfo,
    muted: bool,
    theme: &Theme,
    pad: Edges,
    on_middle: Option<Msg>,
) -> Option<El<Msg>> {
    let alert = Ink::Own(theme.colors.error);
    let listened = using.iter().any(|used| matches!(used, Use::Microphone(_)));
    let has_camera = using.iter().any(|used| matches!(used, Use::Camera(_)));
    let mut parts: Vec<El<Msg>> = Vec::new();

    if listened || has_camera {
        let mut icons = Vec::new();
        if listened {
            let ink = if muted { Ink::OnSurfaceVariant } else { alert };
            icons.push(El::icon(if muted { "mic-off" } else { "mic" }).ink(ink));
        }
        if has_camera {
            icons.push(El::icon("camera").ink(alert));
        }
        let mut btn = El::press(4.0, icons, listened.then_some(Msg::MicMute));
        if listened {
            btn = btn.on_scroll(Msg::MicVolume);
        }
        if let Some(open) = on_middle {
            btn = btn.on_middle(open);
        }
        parts.push(
            btn.padding(pad)
                .height(Size::Fill(1.0))
                .tooltip(about_media(using, muted)),
        );
    }

    if casts.active > 0 {
        let mut cast_content = vec![El::icon("screen").ink(alert)];
        if casts.stoppable {
            cast_content.push(El::text("Stop", Type::Label).ink(alert));
        }
        let cast_btn = El::press(4.0, cast_content, casts.stoppable.then_some(Msg::StopCasts))
            .padding(pad)
            .height(Size::Fill(1.0))
            .tooltip(about_casts(&casts.descriptions, casts.stoppable));
        parts.push(cast_btn);
    }

    match parts.len() {
        0 => None,
        1 => Some(parts.pop().unwrap().key("privacy")),
        _ => Some(
            El::row(2.0, parts)
                .align(Align::Center)
                .height(Size::Fill(1.0))
                .key("privacy"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_who_records_and_what_a_click_does() {
        let using = [Use::Microphone("Telegram".into()), Use::Microphone("Firefox".into())];
        assert_eq!(
            about_media(&using, false),
            "Microphone: Telegram, Firefox \u{b7} Click to mute"
        );
        assert_eq!(
            about_media(&using[..1], true),
            "Microphone, muted: Telegram \u{b7} Click to unmute"
        );
        assert_eq!(about_media(&[Use::Camera("Webcam".into())], false), "Camera: Webcam");
        assert_eq!(
            about_casts(&["eDP-1 \u{2192} obs".into()], true),
            "Screen shared: eDP-1 \u{2192} obs \u{b7} Click to stop"
        );
        assert_eq!(about_casts(&[], false), "Screen shared");
    }
}
