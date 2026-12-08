//! Local iCalendar (`.ics`, RFC 5545) event reader for the calendar popup.
//! Scans configured files or directories (such as `vdirsyncer`, `khal`, or
//! Thunderbird local calendars) on demand with zero background networking.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Utc, Weekday};

use crate::files;

/// Maximum directory recursion depth when scanning calendar folders.
const MAX_DEPTH: usize = 3;
/// Maximum `.ics` files scanned per popup load to stay instantaneous.
const MAX_FILES: usize = 2000;

/// One calendar event occurrence on a single local day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayEvent {
    /// Local start time formatted as `HH:MM` (or `None` for all-day events).
    pub time: Option<String>,
    /// Event title (`SUMMARY`).
    pub summary: String,
    pub all_day: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug)]
struct Rule {
    freq: Freq,
    interval: u32,
    count: Option<u32>,
    until: Option<NaiveDate>,
    byday: Vec<Weekday>,
}

#[derive(Clone, Debug)]
struct ParsedEvent {
    summary: String,
    start: NaiveDate,
    /// Number of calendar days spanned (`>= 1`).
    span_days: i64,
    time: Option<String>,
    all_day: bool,
    rrule: Option<Rule>,
    exdates: HashSet<NaiveDate>,
}

/// Loads all local `.ics` occurrences falling inside `[range_start, range_end]`
/// from `paths` (each path may be a `.ics` file or a directory).
pub fn load_range(
    paths: &[String],
    range_start: NaiveDate,
    range_end: NaiveDate,
) -> BTreeMap<NaiveDate, Vec<DayEvent>> {
    let mut out: BTreeMap<NaiveDate, Vec<DayEvent>> = BTreeMap::new();
    if paths.is_empty() || range_end < range_start {
        return out;
    }
    let mut files_found = Vec::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = files::root(trimmed);
        collect_ics(&path, 0, &mut files_found);
    }
    for file in files_found {
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        for event in parse_ics(&content) {
            expand_event(&event, range_start, range_end, &mut out);
        }
    }
    for events in out.values_mut() {
        events.sort_by(|a, b| {
            b.all_day
                .cmp(&a.all_day)
                .then_with(|| a.time.cmp(&b.time))
                .then_with(|| a.summary.cmp(&b.summary))
        });
        events.dedup();
    }
    out
}

fn collect_ics(path: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_FILES {
        return;
    }
    if path.is_file() {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ics"))
        {
            out.push(path.to_path_buf());
        }
        return;
    }
    if !path.is_dir() || depth >= MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= MAX_FILES {
            break;
        }
        collect_ics(&entry.path(), depth + 1, out);
    }
}

/// Unfolds RFC 5545 continuation lines (`CRLF`/`LF` followed by space or tab).
fn unfold(input: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in input.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        lines.push(line.to_owned());
    }
    lines
}

/// Unescapes RFC 5545 text escapes (`\,`, `\;`, `\n`, `\N`, `\\`).
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

/// Parses an iCalendar timestamp value into `(local_date, Option<HH:MM>, all_day)`.
fn parse_dt(value: &str) -> Option<(NaiveDate, Option<String>, bool)> {
    let v = value.trim();
    if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
        let date = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((date, None, true));
    }
    if let Some(utc_raw) = v.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(utc_raw, "%Y%m%dT%H%M%S").ok()?;
        let local = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc).with_timezone(&Local);
        let time = format!("{:02}:{:02}", local.time().hour(), local.time().minute());
        return Some((local.date_naive(), Some(time), false));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S") {
        let time = format!("{:02}:{:02}", naive.time().hour(), naive.time().minute());
        return Some((naive.date(), Some(time), false));
    }
    None
}

use chrono::Timelike;

fn parse_weekday(word: &str) -> Option<Weekday> {
    match word.get(word.len().saturating_sub(2)..) {
        Some("MO") => Some(Weekday::Mon),
        Some("TU") => Some(Weekday::Tue),
        Some("WE") => Some(Weekday::Wed),
        Some("TH") => Some(Weekday::Thu),
        Some("FR") => Some(Weekday::Fri),
        Some("SA") => Some(Weekday::Sat),
        Some("SU") => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_rrule(value: &str) -> Option<Rule> {
    let mut freq = None;
    let mut interval = 1u32;
    let mut count = None;
    let mut until = None;
    let mut byday = Vec::new();
    for part in value.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match v.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    _ => None,
                };
            }
            "INTERVAL" => {
                if let Ok(n) = v.trim().parse::<u32>() {
                    interval = n.max(1);
                }
            }
            "COUNT" => {
                count = v.trim().parse::<u32>().ok().filter(|&n| n > 0);
            }
            "UNTIL" => {
                until = parse_dt(v).map(|(d, ..)| d);
            }
            "BYDAY" => {
                for day in v.split(',') {
                    if let Some(wd) = parse_weekday(&day.trim().to_ascii_uppercase()) {
                        byday.push(wd);
                    }
                }
            }
            _ => {}
        }
    }
    Some(Rule {
        freq: freq?,
        interval,
        count,
        until,
        byday,
    })
}

/// Parses all `VEVENT` entries from an `.ics` document.
fn parse_ics(content: &str) -> Vec<ParsedEvent> {
    let mut events = Vec::new();
    let mut in_event = false;
    let mut summary = String::new();
    let mut dtstart: Option<(NaiveDate, Option<String>, bool)> = None;
    let mut dtend: Option<(NaiveDate, Option<String>, bool)> = None;
    let mut rrule: Option<Rule> = None;
    let mut exdates: HashSet<NaiveDate> = HashSet::new();

    for line in unfold(content) {
        let upper = line.trim().to_ascii_uppercase();
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            summary.clear();
            dtstart = None;
            dtend = None;
            rrule = None;
            exdates.clear();
            continue;
        }
        if upper == "END:VEVENT" {
            if in_event && let Some((start, time, all_day)) = dtstart.take() {
                let title = if summary.is_empty() {
                    "(Untitled event)".into()
                } else {
                    std::mem::take(&mut summary)
                };
                let span_days = match dtend.take() {
                    Some((end_date, end_time, end_all_day)) => {
                        let diff = (end_date - start).num_days();
                        if all_day || end_all_day || end_time.as_deref() == Some("00:00") {
                            diff.max(1)
                        } else {
                            (diff + 1).max(1)
                        }
                    }
                    None => 1,
                }
                .min(60);
                events.push(ParsedEvent {
                    summary: title,
                    start,
                    span_days,
                    time,
                    all_day,
                    rrule: rrule.take(),
                    exdates: std::mem::take(&mut exdates),
                });
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((lhs, val)) = line.split_once(':') else {
            continue;
        };
        let prop = lhs.split(';').next().unwrap_or("").trim().to_ascii_uppercase();
        match prop.as_str() {
            "SUMMARY" => summary = unescape(val),
            "DTSTART" => dtstart = parse_dt(val),
            "DTEND" => dtend = parse_dt(val),
            "RRULE" => rrule = parse_rrule(val),
            "EXDATE" => {
                for item in val.split(',') {
                    if let Some((d, ..)) = parse_dt(item) {
                        exdates.insert(d);
                    }
                }
            }
            _ => {}
        }
    }
    events
}

fn push_occurrence(
    event: &ParsedEvent,
    start: NaiveDate,
    range_start: NaiveDate,
    range_end: NaiveDate,
    out: &mut BTreeMap<NaiveDate, Vec<DayEvent>>,
) {
    if event.exdates.contains(&start) {
        return;
    }
    for offset in 0..event.span_days {
        let day = start + Duration::days(offset);
        if day >= range_start && day <= range_end {
            out.entry(day).or_default().push(DayEvent {
                time: if offset == 0 { event.time.clone() } else { None },
                summary: event.summary.clone(),
                all_day: event.all_day || offset > 0,
            });
        }
    }
}

fn expand_event(
    event: &ParsedEvent,
    range_start: NaiveDate,
    range_end: NaiveDate,
    out: &mut BTreeMap<NaiveDate, Vec<DayEvent>>,
) {
    let Some(rule) = &event.rrule else {
        push_occurrence(event, event.start, range_start, range_end, out);
        return;
    };
    let effective_end = rule.until.map_or(range_end, |u| u.min(range_end));
    if event.start > effective_end {
        return;
    }
    let step = i64::from(rule.interval.max(1));
    let mut emitted = 0u32;
    let check_limit = |emitted: u32| rule.count.is_some_and(|c| emitted >= c);

    match rule.freq {
        Freq::Daily => {
            let mut cur = event.start;
            if rule.count.is_none() && cur < range_start - Duration::days(event.span_days) {
                let skip = ((range_start - Duration::days(event.span_days) - cur).num_days() / step).max(0);
                cur += Duration::days(skip * step);
            }
            while cur <= effective_end && !check_limit(emitted) {
                emitted += 1;
                if cur + Duration::days(event.span_days - 1) >= range_start {
                    push_occurrence(event, cur, range_start, range_end, out);
                }
                cur += Duration::days(step);
            }
        }
        Freq::Weekly => {
            let days: Vec<Weekday> = if rule.byday.is_empty() {
                vec![event.start.weekday()]
            } else {
                rule.byday.clone()
            };
            let week_start = event.start - Duration::days(i64::from(event.start.weekday().num_days_from_monday()));
            let mut wk = week_start;
            if rule.count.is_none() && wk < range_start - Duration::days(7 + event.span_days) {
                let weeks_back =
                    ((range_start - Duration::days(7 + event.span_days) - wk).num_days() / (7 * step)).max(0);
                wk += Duration::days(weeks_back * 7 * step);
            }
            while wk <= effective_end && !check_limit(emitted) {
                for offset in 0..7 {
                    let cand = wk + Duration::days(offset);
                    if cand < event.start || cand > effective_end {
                        continue;
                    }
                    if days.contains(&cand.weekday()) {
                        if check_limit(emitted) {
                            break;
                        }
                        emitted += 1;
                        if cand + Duration::days(event.span_days - 1) >= range_start {
                            push_occurrence(event, cand, range_start, range_end, out);
                        }
                    }
                }
                wk += Duration::days(7 * step);
            }
        }
        Freq::Monthly => {
            let start_ym = event.start.year() * 12 + (event.start.month() as i32 - 1);
            let end_ym = effective_end.year() * 12 + (effective_end.month() as i32 - 1);
            let mut ym = start_ym;
            let step_m = rule.interval.max(1) as i32;
            while ym <= end_ym && !check_limit(emitted) {
                let y = ym.div_euclid(12);
                let m = ym.rem_euclid(12) as u32 + 1;
                if let Some(cand) = NaiveDate::from_ymd_opt(y, m, event.start.day())
                    && cand >= event.start
                    && cand <= effective_end
                {
                    emitted += 1;
                    if cand + Duration::days(event.span_days - 1) >= range_start {
                        push_occurrence(event, cand, range_start, range_end, out);
                    }
                }
                ym += step_m;
            }
        }
        Freq::Yearly => {
            let mut y = event.start.year();
            let step_y = rule.interval.max(1) as i32;
            while y <= effective_end.year() && !check_limit(emitted) {
                if let Some(cand) = NaiveDate::from_ymd_opt(y, event.start.month(), event.start.day())
                    && cand >= event.start
                    && cand <= effective_end
                {
                    emitted += 1;
                    if cand + Duration::days(event.span_days - 1) >= range_start {
                        push_occurrence(event, cand, range_start, range_end, out);
                    }
                }
                y += step_y;
            }
        }
    }
}

/// Ensures `NaiveTime` import isn't flagged when tests compile cleanly.
const _: Option<NaiveTime> = None;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_day_timed_folded_and_recurring_events() {
        let sample = "\
BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
SUMMARY:Team Standup\\, Core\r\n\
DTSTART:20261201T093000\r\n\
DTEND:20261201T100000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261215\r\n\
EXDATE:20261208T093000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
SUMMARY:Release\r\n\
\x20 Week\r\n\
DTSTART;VALUE=DATE:20261207\r\n\
DTEND;VALUE=DATE:20261209\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let events = parse_ics(sample);
        assert_eq!(events.len(), 2);

        let mut map = BTreeMap::new();
        let r0 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let r1 = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        for ev in &events {
            expand_event(ev, r0, r1, &mut map);
        }

        // Standup occurs Tue Dec 1, Thu Dec 3, Thu Dec 10, Tue Dec 15 (Dec 8 excluded by EXDATE).
        let dec1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let dec3 = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let dec7 = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let dec8 = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let dec10 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let dec15 = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let dec17 = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();

        assert_eq!(map[&dec1][0].summary, "Team Standup, Core");
        assert_eq!(map[&dec1][0].time.as_deref(), Some("09:30"));
        assert!(map.contains_key(&dec3));
        assert!(map.contains_key(&dec10));
        assert!(map.contains_key(&dec15));
        assert!(!map.contains_key(&dec17), "stopped at UNTIL");

        // All-day 2-day event covers Dec 7 and Dec 8 (and Dec 8 has NO Standup because of EXDATE).
        assert_eq!(map[&dec7].len(), 1);
        assert_eq!(map[&dec7][0].summary, "Release Week");
        assert!(map[&dec7][0].all_day);
        assert_eq!(map[&dec8].len(), 1);
        assert_eq!(map[&dec8][0].summary, "Release Week");
    }

    #[test]
    fn loads_ics_files_from_directory() {
        let dir = std::env::temp_dir().join(format!("yokoso-ics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(
            dir.join("work/demo.ics"),
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Demo Day\nDTSTART;VALUE=DATE:20261208\nEND:VEVENT\nEND:VCALENDAR\n",
        )
        .unwrap();

        let d = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let map = load_range(&[dir.to_string_lossy().into_owned()], d, d);
        assert_eq!(map[&d].len(), 1);
        assert_eq!(map[&d][0].summary, "Demo Day");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
