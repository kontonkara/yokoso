//! The screenshots' page: the toast after each, where they go, and what
//! records the screen.

use yokoso_ui::el::{El, Size};

use super::{Key, Msg, Settings};

pub const NOTIFY: Key = &["shot", "notify"];
pub const FOLDER: Key = &["shot", "folder"];
pub const VIDEOS: Key = &["shot", "videos"];
pub const RECORDER: Key = &["shot", "recorder"];
pub const DELAY: Key = &["shot", "delay"];

impl Settings {
    pub(super) fn shot_page(&self) -> Vec<El<Msg>> {
        let shot = &self.store.config.shot;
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
                    self.setting_below(
                        RECORDER,
                        "Recorder",
                        "What records the screen, {file} where it writes; empty for wf-recorder, else gpu-screen-recorder.",
                        self.typed_field(RECORDER, None, "wf-recorder -f {file}", Size::Fill(1.0)),
                    ),
                ],
            ),
        ]
    }
}
