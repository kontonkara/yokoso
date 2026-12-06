//! Screenshots and recording on the bar's side: what `yokoso msg shot`
//! asks, what the screenshots' folder and the recorder say back, and the
//! part that shows while the screen is recorded. A click on it stops the
//! recording; it is no part the config places, as what records is always
//! shown.

use std::time::Duration;

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    calloop::timer::{TimeoutAction, Timer},
    el::{Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::{Bar, Message, Msg, Place};
use crate::{files, notify, shot};

/// How long what the launcher asked waits, for the launcher to be gone
/// from the picture.
const AFTER_LAUNCHER: f32 = 0.5;

/// The bar recording indicator with live elapsed time; `None` while idle.
pub fn part(recording: Option<&shot::Recording>, theme: &Theme) -> Option<El<Msg>> {
    let rec = recording?;
    let pad = Edges {
        left: theme.sizes.pad * 0.375,
        right: theme.sizes.pad * 0.375,
        ..Edges::default()
    };
    let elapsed = shot::format_elapsed(rec.elapsed_secs());
    let tip = format!("Recording {elapsed} \u{b7} {} \u{b7} Click to stop", rec.summary);
    Some(
        El::press(
            5.0,
            vec![
                El::icon("record").ink(Ink::Own(theme.colors.error)),
                El::text(elapsed, Type::Small)
                    .tabular()
                    .ink(Ink::Own(theme.colors.error)),
            ],
            Some(Msg::RecordStop),
        )
        .key("recording")
        .padding(pad)
        .height(Size::Fill(1.0))
        .tooltip(tip),
    )
}

impl Bar {
    /// The folder watched for screenshots, from the start on.
    pub(super) fn shot_start(&mut self, ui: &mut Ui<Self>) {
        let sender = ui.sender();
        shot::watch(files::root(&self.config.shot.folder), move |said| {
            sender.send(Message::Shot(said)).is_ok()
        });
    }

    /// Arms or drops the 1-second bar timer while a screen recording is active.
    pub(super) fn sync_record_tick(&mut self, ui: &mut Ui<Self>) {
        if self.shot.recording.is_none() {
            if let Some(token) = self.record_tick.take() {
                ui.handle().remove(token);
            }
            return;
        }
        if self.record_tick.is_some() {
            return;
        }
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
                if app.shell.shot.recording.is_none() {
                    app.shell.record_tick = None;
                    return TimeoutAction::Drop;
                }
                app.shell.changed(&mut app.ui);
                TimeoutAction::ToDuration(Duration::from_secs(1))
            })
        {
            self.record_tick = Some(token);
        }
    }

    fn start_recording(&mut self, ui: &mut Ui<Self>, region: Option<shot::Region>) -> Result<(), String> {
        let sender = ui.sender();
        let videos = files::root(&self.config.shot.videos);
        self.shot.record(&self.config.shot, &videos, region, move |said| {
            sender.send(Message::Shot(said)).is_ok()
        })?;
        self.sync_record_tick(ui);
        self.changed(ui);
        Ok(())
    }

    /// What `yokoso msg shot` asks: a screenshot of an area, a screen or a
    /// window, now or after seconds; the recording started (`screen` or `area`)
    /// or stopped; the folder opened.
    pub(super) fn shot_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        let first = words.first().map(String::as_str);
        if let Some(kind) = first.and_then(shot::Kind::parse) {
            let seconds: f32 = match words.get(1) {
                Some(seconds) => seconds
                    .parse()
                    .ok()
                    .filter(|seconds| (0.0..=3600.0).contains(seconds))
                    .ok_or_else(|| format!("seconds to wait, not {seconds}"))?,
                None => 0.0,
            };
            if seconds > 0.0 {
                self.shot_later(ui, seconds, vec![words[0].clone()]);
            } else {
                self.shot.take(kind, &files::root(&self.config.shot.folder));
            }
            return Ok(json!(null));
        }
        match first {
            Some("record") if self.shot.recording.is_none() => match words.get(1).map(String::as_str) {
                None | Some("screen") => self.start_recording(ui, None)?,
                Some("area") => {
                    let sender = ui.sender();
                    shot::pick_area(move |said| sender.send(Message::Shot(said)).is_ok())?;
                    return Ok(json!("picking"));
                }
                Some(other) => return Err(format!("screen or area, not {other}")),
            },
            Some("record" | "stop") => {
                self.shot.stop();
            }
            Some("folder") => shot::open(&files::root(&self.config.shot.folder)),
            Some(other) => return Err(format!("area, screen, window, record, stop or folder, not {other}")),
            None => return Err("area, screen, window, record, stop or folder".into()),
        }
        Ok(json!(self.shot.recording.is_some()))
    }

    /// What the launcher's row asks, once the launcher is out of the
    /// picture.
    pub(super) fn shot_from_launcher(&mut self, ui: &mut Ui<Self>, words: Vec<String>) {
        match words.first().map(String::as_str) {
            // A row that can do nothing: no recorder.
            None => {}
            Some("stop" | "folder") => self.shot_asked(ui, &words),
            Some("record") => self.shot_later(ui, AFTER_LAUNCHER, words),
            Some(_) if words.len() > 1 => self.shot_asked(ui, &words),
            Some(_) => self.shot_later(ui, AFTER_LAUNCHER, words),
        }
    }

    /// `words` asked `seconds` from now.
    fn shot_later(&mut self, ui: &mut Ui<Self>, seconds: f32, words: Vec<String>) {
        let timer = Timer::from_duration(Duration::from_secs_f32(seconds));
        let armed = ui.handle().insert_source(timer, move |_, _, app| {
            app.shell.shot_asked(&mut app.ui, &words);
            TimeoutAction::Drop
        });
        if let Err(error) = armed {
            tracing::warn!(%error, "no timer for a screenshot");
        }
    }

    /// As `shot_ask`, what goes wrong written down: no one waits to hear.
    fn shot_asked(&mut self, ui: &mut Ui<Self>, words: &[String]) {
        if let Err(error) = self.shot_ask(ui, words) {
            tracing::warn!(%error, "capture");
        }
    }

    /// A picture landed in the folder, or the recorder ended: told with a
    /// notification of the shell's own.
    pub(super) fn shot_said(&mut self, ui: &mut Ui<Self>, said: shot::Said) {
        let named = |path: &std::path::Path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let note = match said {
            shot::Said::Saved(path, picture) => {
                crate::sfx::play(&self.config.sounds, crate::sfx::Cue::Screenshot);
                self.shot.last = Some(path.clone());
                self.config
                    .shot
                    .notify
                    .then(|| self.shot.note("Screenshot saved", named(&path), Some(&path), picture))
            }
            shot::Said::Region(Some(region)) => {
                if let Err(error) = self.start_recording(ui, Some(region)) {
                    tracing::warn!(%error, "area recording");
                    Some(self.shot.note("Recording failed", error, None, None))
                } else {
                    None
                }
            }
            shot::Said::Region(None) => None,
            shot::Said::Ended(file) => {
                let Some(recording) = self.shot.recording.take() else {
                    return;
                };
                self.sync_record_tick(ui);
                self.changed(ui);
                if file.metadata().is_ok_and(|file| file.len() > 0) {
                    self.shot.last = Some(file.clone());
                    let summary = if recording.stopping {
                        "Recording saved"
                    } else {
                        "The recorder stopped by itself"
                    };
                    (self.config.shot.notify || !recording.stopping)
                        .then(|| self.shot.note(summary, named(&file), Some(&file), None))
                } else {
                    Some(
                        self.shot
                            .note("Recording failed", "The recorder left no file".into(), None, None),
                    )
                }
            }
        };
        if let Some(note) = note {
            self.notified(ui, notify::Said::Notify(Box::new(note)));
        }
    }
}

impl Bar {
    /// What `msg dump` says of it: the module's own, and where its part is
    /// on a bar, its tab in the launcher.
    pub(super) fn shot_dump(&self) -> Value {
        let part = self
            .surfaces
            .iter()
            .filter(|(place, _)| matches!(place, Place::Screen(_) | Place::Window))
            .find_map(|(_, surface)| surface.tree.rect_of("recording"));
        // Its tab in the launcher, to see that it is not cut off.
        let tab = self
            .launcher
            .panel
            .tree
            .rect_of(("tab", super::launcher::Mode::Capture));
        let mut dump = self.shot.dump();
        dump["part"] = json!(part.map(|r| [r.x, r.y, r.w, r.h]));
        dump["tab"] = json!(tab.map(|r| [r.x, r.y, r.w, r.h]));
        dump
    }
}
