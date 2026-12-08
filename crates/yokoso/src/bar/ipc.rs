//! IPC command handling and live state dump for `Bar`.

use serde_json::{Value, json};
use yokoso_ui::app::Ui;

use super::{Bar, PART_KEYS, battery, calendar, control, history, network, open_settings, osd, popup, workspaces};
use crate::{nm, notify, pw, upower};

impl crate::ipc::Answer for Bar {
    fn answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            // The sound page asked for its state, or to do something.
            Some("control") if words.len() > 2 && words[1] == "sound" => control::sound::ask(self, &words[2..]),
            Some("ping") => Ok(json!("pong")),
            // The Wi-Fi page by words: `control wifi list`, `connect`, and the rest.
            Some("control") if words.get(1).map(String::as_str) == Some("wifi") => {
                control::wifi::answer(self, &words[2..])
            }
            Some("launcher") => {
                self.launcher_ask(ui, &words[1..]);
                Ok(json!(null))
            }
            Some("night") => self.night_ask(ui, &words[1..]),
            // The lock screen is a process of its own: only started here.
            Some("lock") => crate::lock::spawn().map(|()| json!(null)),
            Some("idle") => self.idle_ask(ui, &words[1..]),
            Some("game") => {
                match words.get(1).map(String::as_str) {
                    Some("on") => self.set_game_manual(ui, true),
                    Some("off") => self.set_game_manual(ui, false),
                    Some("toggle") => self.set_game_manual(ui, !self.game_manual),
                    Some("state") | None => {}
                    Some(other) => return Err(format!("on, off, toggle or state, not {other}")),
                }
                Ok(json!({
                    "active": self.game_active(),
                    "manual": self.game_manual,
                    "auto": self.game_auto,
                }))
            }
            Some("session") => self.session_answer(ui, &words[1..]),
            Some("shot") => self.shot_ask(ui, &words[1..]),
            Some("clipboard") => self.clipboard_ask(ui, &words[1..]),
            Some("reload") => {
                self.apply(ui, crate::config::load(&crate::config::dir()));
                match &self.config_error {
                    Some(error) => Err(error.clone()),
                    None => Ok(json!(null)),
                }
            }
            Some("bar") => {
                self.hidden = match words.get(1).map(String::as_str) {
                    Some("show") => false,
                    Some("hide") => true,
                    Some("toggle") | None => !self.hidden,
                    Some(other) => return Err(format!("show, hide or toggle, not {other}")),
                };
                ui.refresh_surfaces();
                Ok(json!(!self.hidden))
            }
            // The control center's power page, asked without the panel: the
            // profile and the battery as it says them; a profile asked for by
            // name, or the next one.
            Some("control") if words.get(1).map(String::as_str) == Some("power") => {
                control::power::answer(self, ui, &words[2..])
            }
            // The control center's Bluetooth page, asked without the panel: the
            // adapter and its devices; a device connected, paired, forgotten by
            // its address, the pairing's question answered.
            Some("control") if words.get(1).map(String::as_str) == Some("bluetooth") => {
                control::bluetooth::answer(self, ui, &words[2..])
            }
            // The control center itself: shown at a page, or put away.
            Some("control") => control::ask(self, ui, &words[1..]),
            // The settings window, at a page: another process.
            Some("settings") => {
                open_settings(words.get(1).map(String::as_str));
                Ok(json!(null))
            }
            Some("wallpaper") => self.wallpaper_ask(ui, &words[1..]),
            Some("palette") => Ok(crate::palette::value(&self.theme)),
            Some("notify") => {
                let req = match words.get(1) {
                    Some(raw) if raw.starts_with('{') => {
                        serde_json::from_str::<notify::CliNotify>(raw).map_err(|e| format!("bad notify payload: {e}"))?
                    }
                    Some(summary) => notify::CliNotify {
                        summary: summary.clone(),
                        body: words.get(2).cloned().unwrap_or_default(),
                        ..notify::CliNotify::default()
                    },
                    None => return Err("usage: notify <summary> [body]".into()),
                };
                self.local_notify_id = self.local_notify_id.wrapping_add(1).max(0x4000_0000);
                let id = self.local_notify_id;
                let note = notify::from_cli(req, id);
                self.notified(ui, notify::Said::Notify(Box::new(note)));
                Ok(json!(id))
            }
            // A pill to see how it looks, as the settings window asks: the
            // first kind the config does not hide, as things are now.
            Some("osd") if words.get(1).map(String::as_str) == Some("try") => {
                let out = |sound: &pw::Sound| match sound {
                    pw::Sound::Out(out) => Some(out.clone()),
                    _ => None,
                };
                let (sound, mic) = (out(&self.sound), out(&self.mic));
                let layouts = &self.niri.layouts;
                let kinds = [
                    osd::Shows::Volume {
                        level: sound.as_ref().map_or(0.5, |out| out.volume),
                        muted: sound.as_ref().is_some_and(|out| out.muted),
                    },
                    osd::Shows::Mic {
                        level: mic.as_ref().map_or(0.5, |out| out.volume),
                        muted: mic.as_ref().is_some_and(|out| out.muted),
                    },
                    osd::Shows::Output {
                        name: sound.map_or_else(|| "Speakers".into(), |out| out.description),
                    },
                    osd::Shows::Brightness {
                        level: self.brightness.unwrap_or(0.5),
                    },
                    osd::Shows::Layout {
                        name: layouts
                            .names
                            .get(layouts.current_idx)
                            .cloned()
                            .unwrap_or_else(|| "English".into()),
                    },
                ];
                let hidden = &self.config.osd.hidden;
                let shows = kinds
                    .into_iter()
                    .find(|shows| !hidden.iter().any(|hidden| hidden == shows.group()))
                    .ok_or("every kind is hidden")?;
                let group = shows.group();
                self.show_osd(ui, shows);
                Ok(json!(group))
            }
            Some("notifications") => {
                match words.get(1).map(String::as_str) {
                    Some("quiet") => match words.get(2).map(String::as_str) {
                        Some("on") => {
                            self.quiet_until = None;
                            self.quiet_gen = self.quiet_gen.wrapping_add(1);
                            self.notes.set_quiet(true);
                        }
                        Some("off") => self.set_quiet_minutes(ui, 0),
                        Some("toggle") | None => {
                            self.quiet_until = None;
                            self.quiet_gen = self.quiet_gen.wrapping_add(1);
                            self.notes.set_quiet(!self.notes.quiet);
                        }
                        Some(word) => {
                            let minutes = word
                                .parse::<u64>()
                                .map_err(|_| format!("on, off, toggle or minutes, not {word}"))?;
                            self.set_quiet_minutes(ui, minutes.min(720));
                        }
                    },
                    // What a click on a button or a typed reply does, by hand.
                    Some("invoke") => {
                        let id = words
                            .get(2)
                            .and_then(|id| id.parse().ok())
                            .ok_or("invoke <id> [action]")?;
                        let key = words.get(3).cloned().unwrap_or_else(|| "default".into());
                        self.tell(notify::Ask::Invoke(id, key, None));
                    }
                    Some("reply") => {
                        let id = words.get(2).and_then(|id| id.parse().ok()).ok_or("reply <id> <text>")?;
                        self.tell(notify::Ask::Reply(id, words[3..].join(" ")));
                    }
                    Some("clear") => {
                        for id in self.notes.clear(words.get(2).map(String::as_str)) {
                            self.tell(notify::Ask::Closed(id, notify::Reason::Dismissed));
                        }
                    }
                    Some(other) => {
                        return Err(format!(
                            "quiet [on|off|toggle], clear [app], invoke <id> [action] or reply <id> <text>, not {other}"
                        ));
                    }
                    None => {}
                }
                self.refresh_history(ui);
                self.changed(ui);
                Ok(json!({ "quiet": self.notes.quiet, "count": self.notes.list.len() }))
            }
            Some("stats") => {
                let stats = ui.stats();
                Ok(json!({
                    "wakeups": stats.wakeups,
                    "frames": stats.frames,
                    "last_frame_ms": stats.last_frame * 1000.0,
                    "partial": stats.partial,
                }))
            }
            Some("dump") => Ok(json!({
                "config_error": self.config_error,
                "hidden": self.hidden,
                "auto_hide": self.config.bar.auto_hide,
                "theme": {
                    "dark": self.theme.palette.dark,
                    "base16": self.theme.palette.base16.is_some(),
                    "seed": self.theme.palette.seed.0,
                    "stiffness": self.theme.motion.global.stiffness,
                    "speed": self.theme.motion.speed,
                    "mode": format!("{:?}", self.theme.motion.mode),
                },
                "time": self.time,
                "date": self.date,
                "layouts": self.niri.layouts.names,
                "using": self.using.iter().map(|used| format!("{used:?}")).collect::<Vec<_>>(),
                "media": self.media.as_ref().map(|p| json!({ "title": p.title, "playing": p.playing })),
                "redrawn": self.redrawn,
                "launcher": self.launcher.dump(),
                "mixer": control::sound::dump(self),
                "night": self.night_dump(ui),
                "control": control::dump(self),
                "game": {
                    "active": self.game_active(),
                    "manual": self.game_manual,
                    "auto": self.game_auto,
                },
                "idle": self.idle.dump(&self.config.idle),
                "session": self.session.dump(),
                "shot": self.shot_dump(),
                "clipboard": self.clipboard_dump(),
                "notifications": {
                    "serving": self.serving,
                    "quiet": self.notes.quiet,
                    "unread": self.notes.unread,
                    "toasts": self.toasts.list.iter().filter(|t| !t.leaving).map(|t| t.id).collect::<Vec<_>>(),
                    "waiting": self.toasts.waiting,
                    "toast_rects": self.toasts.rects().iter().map(|r| [r.x, r.y, r.w, r.h]).collect::<Vec<_>>(),
                    // The toasts' buttons, where they are in their column,
                    // for a test to press: one of the shell's own has them.
                    "toast_actions": self.toasts.list.iter()
                        .filter(|toast| !toast.leaving)
                        .flat_map(|toast| {
                            self.notes.list.iter()
                                .filter(|note| note.id == toast.id)
                                .flat_map(|note| note.actions.iter().map(|(key, _)| json!({
                                    "id": note.id,
                                    "key": key,
                                    "rect": self.toasts.action_rect(note.id, key)
                                        .map(|r| [r.x, r.y, r.w, r.h]),
                                })))
                        })
                        .collect::<Vec<_>>(),
                    "list": self.notes.list.iter().map(|n| json!({
                        "id": n.id, "app": n.app, "summary": n.summary, "body": n.body,
                        "urgency": n.urgency, "actions": n.actions, "reply": n.reply,
                        "icon": n.icon.as_ref().map(|p| [p.width, p.height]),
                        "image": n.image.as_ref().map(|p| [p.width, p.height]),
                    })).collect::<Vec<_>>(),
                },
                "osd": self.osd_on.map(|_| json!({
                    "shows": self.osd.shows.as_ref().map(|shows| format!("{shows:?}")),
                    "leaving": self.osd.gone(),
                })),
                "tips": self.surfaces.values().map(|s| s.tree.tooltips_shown()).sum::<usize>(),
                "popup": self.popup.as_ref().map(|open| json!({
                    "open": open.panel.open,
                    "visible": open.panel.visible(),
                    "shape": [open.panel.shape().x, open.panel.shape().y, open.panel.shape().w, open.panel.shape().h],
                    "to": [open.panel.content_rect().x, open.panel.content_rect().y, open.panel.content_rect().w, open.panel.content_rect().h],
                    "shows": match &open.shows {
                        popup::Shows::History => json!({
                            "history": history::rows(&self.notes.list, &self.folded).len(),
                            "quiet": open.panel.tree.rect_of("quiet").map(|r| [r.x, r.y, r.w, r.h]),
                            "settings": open.panel.tree.rect_of("settings").map(|r| [r.x, r.y, r.w, r.h]),
                            "head": (["title", "quiet-label", "quiet", "clear", "settings"].map(|key| {
                                open.panel.tree.rect_of(key).map(|r| [r.x, r.y, r.w, r.h])
                            })),
                        }),
                        popup::Shows::Calendar { shown, selected } => {
                            // The arrows' icons, and the Saturday and Sunday of the first week below them.
                            let tree = &open.panel.tree;
                            let rect = |r: Option<yokoso_ui::geometry::Rect>| r.map(|r| [r.x, r.y, r.w, r.h]);
                            let first = calendar::weeks(shown.0, shown.1)[0].1;
                            let day = |d: chrono::NaiveDate| {
                                use chrono::Datelike;
                                rect(tree.rect_of(("day", d.num_days_from_ce())))
                            };
                            let events: Vec<&str> = self
                                .cal_events
                                .get(selected)
                                .map(|list| list.iter().map(|ev| ev.summary.as_str()).collect())
                                .unwrap_or_default();
                            json!({
                                "calendar": [shown.0, shown.1],
                                "selected": selected.to_string(),
                                "events": events,
                                "arrows": [rect(tree.rect_of(("arrow", "chevron-left"))), rect(tree.rect_of(("arrow", "chevron-right")))],
                                "weekend": [day(first[5]), day(first[6])],
                            })
                        }
                        popup::Shows::Menu { entries, trail, .. } => json!({
                            "menu": entries.iter().map(|e| e.label.clone()).collect::<Vec<_>>(),
                            "depth": trail.len(),
                        }),
                        popup::Shows::Control { page, .. } => json!({ "control": page }),
                        popup::Shows::Units => json!({
                            "units": self.units.iter().map(crate::units::FailedUnit::key).collect::<Vec<_>>(),
                        }),
                        popup::Shows::System => json!({
                            "cpu": self.system.cpu_pct,
                            "mem": self.system.mem_pct,
                            "temp": self.system.temp_c,
                        }),
                        popup::Shows::Weather => json!({
                            "weather": self.weather,
                            "coords": self.config.weather_coords(),
                        }),
                        popup::Shows::Media => json!({
                            "media": self.active_media().map(|p| json!({
                                "name": p.name,
                                "title": p.title,
                                "playing": p.playing,
                                "shuffle": p.shuffle,
                                "loop_status": p.loop_status.map(|s| s.as_str()),
                            })),
                            "players": self.media_players.len(),
                            "play_pause": open.panel.tree.rect_of("media-play-pause").map(|r| [r.x, r.y, r.w, r.h]),
                            "next": open.panel.tree.rect_of("media-next").map(|r| [r.x, r.y, r.w, r.h]),
                            "prev": open.panel.tree.rect_of("media-prev").map(|r| [r.x, r.y, r.w, r.h]),
                            "shuffle": open.panel.tree.rect_of("media-shuffle").map(|r| [r.x, r.y, r.w, r.h]),
                            "loop": open.panel.tree.rect_of("media-loop").map(|r| [r.x, r.y, r.w, r.h]),
                        }),
                    },
                    "rows": open.panel.tree.nodes().iter().filter(|n| n.role == yokoso_ui::el::tree::Role::Button).map(|n| [n.rect.x, n.rect.y, n.rect.w, n.rect.h]).collect::<Vec<_>>(),
                })),
                "tray": self.tray.iter().map(|item| json!({ "title": item.title, "status": item.status, "icon": item.icon.as_ref().map(|p| [p.width, p.height]) })).collect::<Vec<_>>(),
                "sound": match &self.sound {
                    pw::Sound::Out(out) => json!({
                        "name": out.name,
                        "volume": (f64::from(out.volume) * 100.0).round() / 100.0,
                        "muted": out.muted,
                    }),
                    other => json!(format!("{other:?}")),
                },
                "network": match &self.net {
                    nm::Net::Up(network) => json!({
                        "name": network.name,
                        "link": format!("{:?}", network.link),
                        "vpns": network::vpns(network, &self.config.bar.network.vpn),
                        "airplane": matches!(network::flying(&self.net, self.airplane), nm::Net::Up(shown) if shown.airplane),
                    }),
                    nm::Net::Unknown => json!(null),
                },
                "battery": match self.power {
                    upower::Power::Battery(battery) => json!({ "percentage": battery.percentage, "charge": format!("{:?}", battery.charge), "about": battery::about(&battery) }),
                    other => json!(format!("{other:?}")),
                },
                "layout": self.niri.layouts.names.get(self.niri.layouts.current_idx),
                "bars": self.surfaces.iter().map(|(place, surface)| json!({
                    "place": format!("{place:?}"),
                    "nodes": surface.tree.nodes().iter().map(|node| json!({
                        "id": format!("{:016x}", node.id),
                        "role": format!("{:?}", node.role),
                        "rect": [node.rect.x, node.rect.y, node.rect.w, node.rect.h],
                    })).collect::<Vec<_>>(),
                    "leaving": surface.tree.leaving_count(),
                    // Where each part shows now, gliding: across, and how wide.
                    "shown": (PART_KEYS
                        .iter()
                        .filter_map(|key| Some((key.to_string(), surface.tree.shown_of(*key).map(|r| json!([r.x, r.w]))?)))
                        .collect::<serde_json::Map<_, _>>()),
                    "launcher": surface.tree.rect_of("launcher").map(|r| [r.x, r.y, r.w, r.h]),
                    "control": surface.tree.rect_of("control").map(|r| [r.x, r.y, r.w, r.h]),
                    "clock": surface.tree.rect_of("clock").map(|r| [r.x, r.y, r.w, r.h]),
                    "layout": surface.tree.rect_of("layout").map(|r| [r.x, r.y, r.w, r.h]),
                    "battery": surface.tree.rect_of("battery").map(|r| [r.x, r.y, r.w, r.h]),
                    "network": surface.tree.rect_of("network").map(|r| [r.x, r.y, r.w, r.h]),
                    "notifications": surface.tree.rect_of("notifications").map(|r| [r.x, r.y, r.w, r.h]),
                    "sound": surface.tree.rect_of("sound").map(|r| [r.x, r.y, r.w, r.h]),
                    "media": surface.tree.rect_of("media").map(|r| [r.x, r.y, r.w, r.h]),
                    "privacy": surface.tree.rect_of("privacy").map(|r| [r.x, r.y, r.w, r.h]),
                    "power": surface.tree.rect_of("power").map(|r| [r.x, r.y, r.w, r.h]),
                    "tray": self.tray.iter().map(|item| surface.tree.rect_of(("tray", item.address.as_str())).map(|r| [r.x, r.y, r.w, r.h])).collect::<Vec<_>>(),
                    "workspaces": self.screen(*place).map(|(output, _)| self.niri.workspaces_on(&output)
                        .iter()
                        .map(|ws| json!({
                            "id": ws.id,
                            "idx": ws.idx,
                            "active": ws.is_active,
                            "columns": self.niri.columns(ws.id).len(),
                            "rect": surface.tree.rect_of(workspaces::key(ws.id)).map(|r| [r.x, r.y, r.w, r.h]),
                        }))
                        .collect::<Vec<_>>()),
                    "frame": surface.frame.map(|springs| springs.map(|spring| spring.value)),
                })).collect::<Vec<_>>(),
                "outputs": ui.outputs().iter().map(|o| json!({
                    "name": o.name, "description": o.description, "size": o.size,
                })).collect::<Vec<_>>(),
                "surfaces": ui.surface_info().iter().map(|s| json!({
                    "key": s.key, "size": s.size, "scale": s.scale, "frames": s.frames,
                })).collect::<Vec<_>>(),
            }))
            .map(|mut dump: Value| {
                // Put in after: one more key above is more than the macro
                // can take in.
                dump["polkit"] = self.auth.dump();
                if let Some(bars) = dump.get_mut("bars").and_then(Value::as_array_mut) {
                    for (entry, (_, surface)) in bars.iter_mut().zip(self.surfaces.iter()) {
                        if let Some(obj) = entry.as_object_mut() {
                            obj.insert(
                                "weather".into(),
                                json!(surface.tree.rect_of("weather").map(|r| [r.x, r.y, r.w, r.h])),
                            );
                        }
                    }
                }
                dump
            }),
            Some(other) => Err(format!("no such command: {other}")),
            None => Err("no command".into()),
        }
    }
}
