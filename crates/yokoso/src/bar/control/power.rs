//! The control center's power page: the power profile, one of those there
//! are chosen in a row, with what holds it back or who holds it; then the
//! battery in detail: how it is, how long it lasts or charges, what it
//! draws, what age has left of it. Its tile says the profile in use and
//! takes the next one on a press; with no power-profiles-daemon it says so.

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    el::{Edges, El, Ink, Size, Type},
};

use super::{
    super::{Bar, Message, Msg as Sent, battery::span, osd},
    Page, Tile,
};
use crate::{
    ppd::{self, Profile, Profiles},
    upower::{Battery, Charge, Power},
};

/// The page's edges, the room between its parts, and how tall a profile's
/// button, a line of words and a row of the battery's are.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const SEGMENT: f32 = 36.0;
const LINE: f32 = 18.0;
const ROW: f32 = 28.0;
/// How large a profile's icon is.
const GLYPH: f32 = 16.0;

/// What the page keeps, as `bar.control.power`.
#[derive(Default)]
pub struct State {
    /// The power profile and the ones there are; None with no daemon.
    pub profiles: Option<Profiles>,
    /// The profile asked for, until the daemon says which it has.
    pub asked: Option<Profile>,
}

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// A profile chosen on the page.
    Profile(Profile),
    /// The one after the profile in use: a press on the tile or the part.
    Next,
    /// The one above the profile in use or below it, by the wheel's sign,
    /// stopping at either end.
    Step(f32),
}

/// What its service sends from its thread.
pub enum Heard {
    /// What the daemon says now; None with no daemon.
    Profiles(Option<Profiles>),
    /// The daemon did not take the profile asked for.
    Refused,
}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Power(msg))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "power",
        title: "Power",
        view,
        height,
        tile: Some(tile),
        dump,
    })
}

/// Starts what it listens to: the power profile's daemon. The battery is
/// the shell's already.
pub fn start(ui: &mut Ui<Bar>, _bar: &mut Bar) {
    let sender = ui.sender();
    ppd::listen(move |profiles| {
        let heard = Heard::Profiles(profiles);
        sender.send(Message::Control(super::Heard::Power(heard))).is_ok()
    });
}

/// Takes in what its service said: the bar's part drawn again if it shows
/// something else, the OSD naming a profile the daemon moved to.
pub fn heard(bar: &mut Bar, ui: &mut Ui<Bar>, heard: Heard) {
    let state = &mut bar.control.power;
    let before = (state.profiles.clone(), state.asked);
    state.asked = None;
    if let Heard::Profiles(profiles) = heard {
        state.profiles = profiles;
    }
    let now = state.profiles.as_ref().map(|profiles| profiles.active);
    let moved = before.0.as_ref().is_some_and(|was| Some(was.active) != now);
    if (before.0.as_ref(), before.1) != (state.profiles.as_ref(), state.asked) {
        bar.changed(ui);
    }
    if moved && let Some(profile) = now {
        let name = label(profile).into();
        bar.show_osd(ui, osd::Shows::Profile { name });
    }
}

/// Does what its controls ask.
pub fn update(bar: &mut Bar, ui: &mut Ui<Bar>, msg: &Msg) {
    let Some(profiles) = &bar.control.power.profiles else {
        return;
    };
    let profile = match msg {
        Msg::Profile(profile) => *profile,
        Msg::Next => next(profiles),
        // One step at a time: the wheel waits for the daemon.
        Msg::Step(_) if bar.control.power.asked.is_some() => return,
        Msg::Step(steps) => step(profiles, *steps),
    };
    if profile != profiles.active && profiles.offered.contains(&profile) {
        ask(bar, ui, profile);
    }
}

/// Asks the daemon for `profile`: it is the one shown, as waited for, until
/// the daemon says which it has, or that it won't.
fn ask(bar: &mut Bar, ui: &mut Ui<Bar>, profile: Profile) {
    bar.control.power.asked = Some(profile);
    bar.changed(ui);
    let sender = ui.sender();
    ppd::set(profile, move || {
        let _ = sender.send(Message::Control(super::Heard::Power(Heard::Refused)));
    });
}

/// What `yokoso msg control power` answers: all the page says; after
/// `profile <name>` or `cycle`, with that profile asked for first.
pub fn answer(bar: &mut Bar, ui: &mut Ui<Bar>, words: &[String]) -> Result<Value, String> {
    let profiles = bar.control.power.profiles.as_ref();
    if let Some(profile) = asked(profiles, words)?
        && profiles.is_some_and(|profiles| profiles.active != profile)
    {
        ask(bar, ui, profile);
    }
    Ok(dump(bar))
}

/// The icon a profile goes by.
pub fn glyph(profile: Profile) -> &'static str {
    match profile {
        Profile::Saver => "leaf",
        Profile::Balanced => "scales",
        Profile::Performance => "gauge",
    }
}

/// A profile's name as shown.
pub fn label(profile: Profile) -> &'static str {
    match profile {
        Profile::Saver => "Power saver",
        Profile::Balanced => "Balanced",
        Profile::Performance => "Performance",
    }
}
/// The profile after the one in use, among those there are, around from the
/// last to the first: what a press on the tile asks for.
pub fn next(profiles: &Profiles) -> Profile {
    let at = profiles.offered.iter().position(|one| *one == profiles.active);
    let after = at.map_or(0, |at| (at + 1) % profiles.offered.len().max(1));
    profiles.offered.get(after).copied().unwrap_or(profiles.active)
}

/// The profile above the one in use for `steps` up, below it for down,
/// the same at either end.
pub fn step(profiles: &Profiles, steps: f32) -> Profile {
    let at = profiles.offered.iter().position(|one| *one == profiles.active);
    let to = match at {
        Some(at) if steps > 0.0 => at + 1,
        Some(at) if steps < 0.0 => at.wrapping_sub(1),
        _ => return profiles.active,
    };
    profiles.offered.get(to).copied().unwrap_or(profiles.active)
}

/// Why the profile in use is not all it says, or who holds it; None for
/// neither.
pub fn why(profiles: &Profiles) -> Option<String> {
    if profiles.active == Profile::Performance {
        match profiles.degraded.as_str() {
            "" => {}
            "lap-detected" => return Some("Held back: it is on a lap".into()),
            "high-operating-temperature" => return Some("Held back: it is hot".into()),
            other => return Some(format!("Held back: {other}")),
        }
    }
    let hold = profiles.holds.iter().find(|hold| hold.profile == profiles.active)?;
    Some(if hold.application.is_empty() {
        "Held by an application".into()
    } else {
        format!("Held by {}", hold.application)
    })
}

/// What `words` after `yokoso msg control power` ask for: nothing, a
/// profile by its name, or the next one.
pub fn asked(profiles: Option<&Profiles>, words: &[String]) -> Result<Option<Profile>, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let wanted = match words[..] {
        [] => return Ok(None),
        ["cycle"] => None,
        ["profile", name] => {
            Some(Profile::from_name(name).ok_or_else(|| format!("power-saver, balanced or performance, not {name}"))?)
        }
        _ => return Err("control power [profile <name> | cycle]".into()),
    };
    let profiles = profiles.ok_or("no power-profiles-daemon")?;
    match wanted {
        None => Ok(Some(next(profiles))),
        Some(profile) if profiles.offered.contains(&profile) => Ok(Some(profile)),
        Some(profile) => Err(format!("no {} profile here", profile.name())),
    }
}

/// How the battery is, in a word or two.
pub fn state_of(battery: &Battery) -> &'static str {
    match battery.charge {
        Charge::Charging => "Charging",
        Charge::Discharging => "On battery",
        Charge::Empty => "Empty",
        Charge::Full => "Full",
        Charge::Holding => "Plugged in, not charging",
        Charge::Unknown => "Unknown",
    }
}

/// How long it lasts, or charges, and what to call that; None while UPower
/// doesn't know.
pub fn time(battery: &Battery) -> Option<(&'static str, String)> {
    match battery.charge {
        Charge::Charging if battery.to_full > 0 => Some(("Until full", span(battery.to_full))),
        Charge::Discharging | Charge::Empty if battery.to_empty > 0 => Some(("Time left", span(battery.to_empty))),
        _ => None,
    }
}

/// What it draws, or takes in while it charges; None at rest.
pub fn draw(battery: &Battery) -> Option<(&'static str, String)> {
    if battery.rate < 0.05 {
        return None;
    }
    let name = if battery.charge == Charge::Charging {
        "Charging at"
    } else {
        "Power draw"
    };
    Some((name, format!("{:.1} W", battery.rate)))
}

/// What it still holds of what it held new, with a word for it; None while
/// that isn't known.
pub fn health(capacity: f64) -> Option<String> {
    if capacity.is_nan() || capacity <= 0.0 {
        return None;
    }
    let word = match capacity {
        c if c >= 80.0 => "Good",
        c if c >= 60.0 => "Fair",
        _ => "Worn",
    };
    Some(format!("{word}, {:.0}% of new", capacity.min(100.0)))
}

/// The battery's rows on the page: a name and what it is.
pub fn rows(battery: &Battery) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        ("Charge", format!("{:.0}%", battery.percentage)),
        ("State", state_of(battery).to_owned()),
    ];
    rows.extend(time(battery));
    rows.extend(draw(battery));
    rows.extend(health(battery.wear.capacity).map(|health| ("Health", health)));
    if battery.wear.cycles > 0 {
        rows.push(("Charge cycles", battery.wear.cycles.to_string()));
    }
    rows
}

/// What the tile says and does: the profile in use, lit while it is not the
/// balanced one, the next one on a press.
fn tile(bar: &Bar) -> Tile {
    let state = &bar.control.power;
    let shown = state
        .profiles
        .as_ref()
        .map(|profiles| state.asked.unwrap_or(profiles.active));
    Tile {
        on: shown.is_some_and(|profile| profile != Profile::Balanced),
        pending: state.asked.is_some(),
        line: shown.map_or("Not available", label).into(),
        press: state.profiles.as_ref().map(|_| say(Msg::Next)),
    }
}

/// The bar's part: a bolt, quiet for the balanced profile, in the accent
/// for the saver; the next one on a click, a step on the wheel. None with
/// fewer than two profiles.
pub fn part(bar: &Bar, pad: Edges) -> Option<El<Sent>> {
    let state = &bar.control.power;
    let profiles = state.profiles.as_ref().filter(|profiles| profiles.offered.len() > 1)?;
    let shown = state.asked.unwrap_or(profiles.active);
    let ink = match shown {
        Profile::Saver => Ink::Primary,
        Profile::Balanced => Ink::OnSurfaceVariant,
        Profile::Performance => Ink::OnSurface,
    };
    let tip = match why(profiles) {
        Some(why) => format!("{} \u{b7} {why}", label(shown)),
        None => label(shown).into(),
    };
    Some(
        El::press(4.0, vec![El::icon("bolt").ink(ink)], Some(say(Msg::Next)))
            .on_scroll(|steps| say(Msg::Step(steps)))
            .key("power")
            .padding(pad)
            .height(Size::Fill(1.0))
            .tooltip(tip),
    )
}

/// A line of small, quiet words.
fn note(text: impl Into<String>, key: &'static str) -> El<Sent> {
    El::text(text, Type::Small)
        .ink(Ink::OnSurfaceVariant)
        .ellipsis()
        .key(key)
        .width(Size::Fill(1.0))
        .height(Size::Fixed(LINE))
}

/// The page under its title: the profiles in a row, the one in use chosen;
/// a line for what holds it; the battery's rows.
fn view(bar: &Bar) -> El<Sent> {
    let state = &bar.control.power;
    let mut parts = Vec::new();
    match &state.profiles {
        Some(profiles) => {
            let shown = state.asked.unwrap_or(profiles.active);
            let choices = profiles
                .offered
                .iter()
                .map(|&profile| {
                    // Its icon and name together in the middle of the
                    // segment, clear of both its edges.
                    let face = El::icon(glyph(profile))
                        .width(Size::Fixed(GLYPH))
                        .height(Size::Fixed(GLYPH));
                    let mark = El::row(6.0, vec![face, El::text(label(profile), Type::Label)]);
                    let name = El::row(0.0, vec![El::spacer(), mark, El::spacer()]).width(Size::Fill(1.0));
                    El::press(0.0, vec![name], Some(say(Msg::Profile(profile))))
                        .selected(profile == shown)
                        .pending(state.asked == Some(profile))
                        .key(("power:profile", profile.name()))
                        .width(Size::Fill(1.0))
                        .height(Size::Fill(1.0))
                })
                .collect();
            parts.push(El::row(4.0, choices).key("power:profiles").height(Size::Fixed(SEGMENT)));
            if let Some(why) = why(profiles) {
                parts.push(note(why, "power:why"));
            }
        }
        None => parts.push(note(
            "No power profiles: power-profiles-daemon is not there",
            "power:none",
        )),
    }
    if let Power::Battery(battery) = &bar.power {
        for (name, value) in rows(battery) {
            let row = vec![
                El::text(name, Type::Body)
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
                El::text(value, Type::Body).tabular(),
            ];
            parts.push(El::row(8.0, row).key(("power:row", name)).height(Size::Fixed(ROW)));
        }
    }
    El::column(GAP, parts).padding(Edges::all(PAD)).width(Size::Fill(1.0))
}

/// How tall the view is: its parts are as tall as they are told, whatever
/// the width.
fn height(bar: &Bar, _width: f32) -> f32 {
    let state = &bar.control.power;
    let mut parts = match &state.profiles {
        Some(profiles) if why(profiles).is_some() => vec![SEGMENT, LINE],
        Some(_) => vec![SEGMENT],
        None => vec![LINE],
    };
    if let Power::Battery(battery) = &bar.power {
        parts.extend(rows(battery).iter().map(|_| ROW));
    }
    2.0 * PAD + parts.iter().sum::<f32>() + GAP * (parts.len() as f32 - 1.0)
}

/// All of it, for the dump and `yokoso msg control power`.
fn dump(bar: &Bar) -> Value {
    let state = &bar.control.power;
    let profiles = state.profiles.as_ref();
    let tile = tile(bar);
    json!({
        "tile": { "line": tile.line, "on": tile.on, "pending": tile.pending },
        "profile": profiles.map(|profiles| profiles.active.name()),
        "asked": state.asked.map(Profile::name),
        "profiles": profiles.map(|profiles| profiles.offered.iter().map(|one| one.name()).collect::<Vec<_>>()),
        "degraded": profiles.map(|profiles| profiles.degraded.clone()),
        "holds": profiles.map(|profiles| profiles.holds.iter().map(|hold| json!({
            "profile": hold.profile.name(),
            "reason": hold.reason,
            "application": hold.application,
        })).collect::<Vec<_>>()),
        "why": profiles.and_then(why),
        "height": height(bar, 0.0),
        "battery": match &bar.power {
            Power::Battery(battery) => json!({
                "percentage": battery.percentage,
                "state": state_of(battery),
                "to_empty": battery.to_empty,
                "to_full": battery.to_full,
                "rate": battery.rate,
                "capacity": battery.wear.capacity,
                "cycles": battery.wear.cycles,
                "rows": rows(battery).iter().map(|(name, value)| json!([name, value])).collect::<Vec<_>>(),
            }),
            _ => json!(null),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ppd::Hold, upower::Wear};

    fn profiles(active: Profile) -> Profiles {
        Profiles {
            active,
            offered: Profile::ALL.to_vec(),
            degraded: String::new(),
            holds: Vec::new(),
        }
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_wheel_steps_up_and_down_and_stops_at_the_ends() {
        assert_eq!(step(&profiles(Profile::Balanced), 1.0), Profile::Performance);
        assert_eq!(step(&profiles(Profile::Balanced), -0.2), Profile::Saver);
        assert_eq!(step(&profiles(Profile::Performance), 1.0), Profile::Performance);
        assert_eq!(step(&profiles(Profile::Saver), -1.0), Profile::Saver);
        assert_eq!(step(&profiles(Profile::Balanced), 0.0), Profile::Balanced);
    }

    #[test]
    fn the_tile_goes_around_the_profiles_there_are() {
        assert_eq!(next(&profiles(Profile::Saver)), Profile::Balanced);
        assert_eq!(next(&profiles(Profile::Balanced)), Profile::Performance);
        assert_eq!(next(&profiles(Profile::Performance)), Profile::Saver);
        // A machine without performance has two to go between.
        let mut two = profiles(Profile::Balanced);
        two.offered = vec![Profile::Saver, Profile::Balanced];
        assert_eq!(next(&two), Profile::Saver);
    }

    #[test]
    fn performance_held_back_says_why_and_a_hold_says_by_whom() {
        let mut fast = profiles(Profile::Performance);
        assert_eq!(why(&fast), None);
        fast.degraded = "high-operating-temperature".into();
        assert_eq!(why(&fast).as_deref(), Some("Held back: it is hot"));
        fast.degraded = "lap-detected".into();
        assert_eq!(why(&fast).as_deref(), Some("Held back: it is on a lap"));
        // Held back is about performance alone.
        let mut calm = profiles(Profile::Balanced);
        calm.degraded = "lap-detected".into();
        assert_eq!(why(&calm), None);
        let mut saving = profiles(Profile::Saver);
        saving.holds.push(Hold {
            profile: Profile::Saver,
            reason: "battery is low".into(),
            application: "zyxw.Player".into(),
        });
        assert_eq!(why(&saving).as_deref(), Some("Held by zyxw.Player"));
    }

    #[test]
    fn a_profile_is_asked_for_by_name_or_as_the_next() {
        let balanced = profiles(Profile::Balanced);
        assert_eq!(asked(Some(&balanced), &[]), Ok(None));
        assert_eq!(asked(None, &[]), Ok(None));
        assert_eq!(
            asked(Some(&balanced), &words(&["cycle"])),
            Ok(Some(Profile::Performance))
        );
        assert_eq!(
            asked(Some(&balanced), &words(&["profile", "power-saver"])),
            Ok(Some(Profile::Saver))
        );
        assert!(asked(Some(&balanced), &words(&["profile", "turbo"])).is_err());
        assert!(asked(None, &words(&["cycle"])).is_err());
        let mut two = profiles(Profile::Balanced);
        two.offered = vec![Profile::Saver, Profile::Balanced];
        assert!(asked(Some(&two), &words(&["profile", "performance"])).is_err());
    }

    #[test]
    fn the_battery_says_how_long_what_it_draws_and_how_worn_it_is() {
        let mut battery = Battery {
            percentage: 86.0,
            charge: Charge::Discharging,
            to_empty: 7500,
            to_full: 0,
            rate: 8.42,
            wear: Wear {
                capacity: 91.6,
                cycles: 312,
            },
        };
        assert_eq!(
            rows(&battery),
            vec![
                ("Charge", "86%".to_owned()),
                ("State", "On battery".to_owned()),
                ("Time left", "2 h 5 min".to_owned()),
                ("Power draw", "8.4 W".to_owned()),
                ("Health", "Good, 92% of new".to_owned()),
                ("Charge cycles", "312".to_owned()),
            ]
        );
        battery.charge = Charge::Charging;
        battery.to_full = 2400;
        assert_eq!(time(&battery), Some(("Until full", "40 min".to_owned())));
        assert_eq!(draw(&battery), Some(("Charging at", "8.4 W".to_owned())));
        // What UPower doesn't know is left out, not shown as nought.
        battery.to_full = 0;
        battery.rate = 0.0;
        battery.wear = Wear::default();
        assert_eq!(
            rows(&battery),
            vec![("Charge", "86%".to_owned()), ("State", "Charging".to_owned())]
        );
    }

    #[test]
    fn each_profile_goes_by_a_glyph_of_its_own() {
        let glyphs: Vec<_> = Profile::ALL.iter().map(|one| glyph(*one)).collect();
        assert_eq!(glyphs, ["leaf", "scales", "gauge"]);
        for name in glyphs {
            assert!(
                yokoso_ui::icons::names().any(|known| known == name),
                "no {name} among the icons"
            );
        }
    }

    #[test]
    fn health_has_a_word_for_it() {
        assert_eq!(health(100.0).as_deref(), Some("Good, 100% of new"));
        assert_eq!(health(104.0).as_deref(), Some("Good, 100% of new"));
        assert_eq!(health(72.4).as_deref(), Some("Fair, 72% of new"));
        assert_eq!(health(41.0).as_deref(), Some("Worn, 41% of new"));
        assert_eq!(health(0.0), None);
    }
}
