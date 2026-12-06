//! The screenshots and screen recording page: toast notifications, folders,
//! delayed screenshots, hardware-accelerated recording options, and custom command override.

use yokoso_ui::el::{El, Size};

use super::{Key, Msg, Settings, word};

pub const NOTIFY: Key = &["shot", "notify"];
pub const FOLDER: Key = &["shot", "folder"];
pub const VIDEOS: Key = &["shot", "videos"];
pub const RECORDER: Key = &["shot", "recorder"];
pub const DELAY: Key = &["shot", "delay"];
pub const RECORD_BACKEND: Key = &["shot", "record", "backend"];
pub const RECORD_CODEC: Key = &["shot", "record", "codec"];
pub const RECORD_FPS: Key = &["shot", "record", "fps"];
pub const RECORD_QUALITY: Key = &["shot", "record", "quality"];
pub const RECORD_AUDIO: Key = &["shot", "record", "audio"];
pub const RECORD_CURSOR: Key = &["shot", "record", "cursor"];
pub const RECORD_FORMAT: Key = &["shot", "record", "format"];
pub const RECORD_DEVICE: Key = &["shot", "record", "device"];

const BACKENDS: [(&str, &str); 4] = [
    ("auto", "Auto"),
    ("gpu-screen-recorder", "gpu-screen-recorder"),
    ("wl-screenrec", "wl-screenrec"),
    ("wf-recorder", "wf-recorder"),
];

const CODECS: [(&str, &str); 4] = [
    ("auto", "Auto"),
    ("h264", "H.264"),
    ("hevc", "HEVC (H.265)"),
    ("av1", "AV1"),
];

const QUALITIES: [(&str, &str); 3] = [("medium", "Medium"), ("high", "High"), ("very-high", "Very high")];

const AUDIOS: [(&str, &str); 4] = [
    ("none", "No audio"),
    ("system", "System audio"),
    ("mic", "Microphone"),
    ("both", "System + Mic"),
];

const FORMATS: [(&str, &str); 2] = [("mp4", "MP4"), ("mkv", "MKV")];

impl Settings {
    pub(super) fn shot_page(&self) -> Vec<El<Msg>> {
        let shot = &self.store.config.shot;
        let rec = &shot.record;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        vec![
            self.group(
                "Screenshots",
                vec![
                    self.setting(
                        NOTIFY,
                        "A toast after each",
                        "After a screenshot or a recording is saved, with what may be done with the file.",
                        toggle(NOTIFY, shot.notify),
                    ),
                    self.setting_below(
                        FOLDER,
                        "They go to",
                        "The folder screenshots are saved in, and watched for new ones.",
                        self.typed_field(FOLDER, None, "~/Pictures/Screenshots", Size::Fill(1.0)),
                    ),
                    self.setting(
                        DELAY,
                        "Delayed by",
                        "Seconds the launcher's delayed rows wait; 0 for none of those rows.",
                        self.count_slider(DELAY, shot.delay as f32, 0.0, 10.0, 1.0),
                    ),
                ],
            ),
            self.group(
                "Recording",
                vec![
                    self.setting_below(
                        VIDEOS,
                        "They go to",
                        "The folder recordings are saved in.",
                        self.typed_field(VIDEOS, None, "~/Videos/Recordings", Size::Fill(1.0)),
                    ),
                    self.setting(
                        RECORD_BACKEND,
                        "Backend",
                        "Recorder to run when Custom command is empty. Auto prefers gpu-screen-recorder, then wl-screenrec, then wf-recorder.",
                        self.choice(RECORD_BACKEND, &BACKENDS, &word(&rec.backend)),
                    ),
                    self.setting(
                        RECORD_CODEC,
                        "Video codec",
                        "Hardware codec used for encoding (paired with VAAPI on wf-recorder).",
                        self.choice(RECORD_CODEC, &CODECS, &word(&rec.codec)),
                    ),
                    self.setting(
                        RECORD_FPS,
                        "Frame rate",
                        "Frames per second captured during recording.",
                        self.count_slider(RECORD_FPS, rec.fps as f32, 15.0, 120.0, 5.0),
                    ),
                    self.setting(
                        RECORD_QUALITY,
                        "Quality",
                        "Visual quality / bitrate preset.",
                        self.choice(RECORD_QUALITY, &QUALITIES, &word(&rec.quality)),
                    ),
                    self.setting(
                        RECORD_AUDIO,
                        "Audio capture",
                        "Audio tracks recorded alongside video.",
                        self.choice(RECORD_AUDIO, &AUDIOS, &word(&rec.audio)),
                    ),
                    self.setting(
                        RECORD_FORMAT,
                        "Container format",
                        "Output file extension and container.",
                        self.choice(RECORD_FORMAT, &FORMATS, &word(&rec.format)),
                    ),
                    self.setting(
                        RECORD_CURSOR,
                        "Show cursor",
                        "Include the pointer cursor in screen recordings.",
                        toggle(RECORD_CURSOR, rec.cursor),
                    ),
                    self.setting_below(
                        RECORD_DEVICE,
                        "VAAPI render device",
                        "DRM node for hardware encoding (e.g. /dev/dri/renderD128). Empty auto-picks the integrated GPU so discrete GPUs stay suspended.",
                        self.typed_field(RECORD_DEVICE, None, "auto (integrated GPU)", Size::Fill(1.0)),
                    ),
                    self.setting_below(
                        RECORDER,
                        "Custom command override",
                        "Optional full command template with {file} (and {geometry}); leaves [shot.record] unused while set.",
                        self.typed_field(RECORDER, None, "leave empty to use the options above", Size::Fill(1.0)),
                    ),
                ],
            ),
        ]
    }
}
