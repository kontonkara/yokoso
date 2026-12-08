//! System resource monitor bar module (CPU, RAM, temperature) and detail popup.
//! Only polled when `system` is placed in the bar.

use std::{fs, path::Path};

use yokoso_ui::{
    el::{Align, CardStyle, Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;

pub const WIDTH: f32 = 320.0;

/// Previous `/proc/stat` totals for computing CPU usage deltas.
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuSample {
    pub idle: u64,
    pub total: u64,
}

/// Snapshot of system resource metrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub cpu_pct: u8,
    pub mem_pct: u8,
    pub mem_used_mb: u64,
    pub mem_total_mb: u64,
    pub swap_used_mb: u64,
    pub swap_total_mb: u64,
    pub temp_c: Option<i32>,
    pub load: [f32; 3],
    pub uptime_secs: u64,
}

impl Stats {
    /// Coarse display key so sub-threshold fluctuations do not trigger redraws.
    pub fn display_key(&self) -> (u8, u8, Option<i32>) {
        (self.cpu_pct, self.mem_pct, self.temp_c)
    }
}

/// Parses the aggregate `cpu ` line from `/proc/stat`.
pub fn parse_cpu_stat(text: &str) -> Option<CpuSample> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|w| w.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
    let total: u64 = nums.iter().copied().sum();
    Some(CpuSample { idle, total })
}

/// Computes CPU usage percent between two `/proc/stat` samples.
pub fn cpu_percent(prev: CpuSample, now: CpuSample) -> u8 {
    let total = now.total.saturating_sub(prev.total);
    let idle = now.idle.saturating_sub(prev.idle);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(idle);
    ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Parses `/proc/meminfo` returning `(mem_used_mb, mem_total_mb, mem_pct, swap_used_mb, swap_total_mb)`.
pub fn parse_meminfo(text: &str) -> (u64, u64, u8, u64, u64) {
    let mut mem_total = 0u64;
    let mut mem_avail = 0u64;
    let mut mem_free = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => mem_total = val,
            "MemAvailable:" => mem_avail = val,
            "MemFree:" => mem_free = val,
            "SwapTotal:" => swap_total = val,
            "SwapFree:" => swap_free = val,
            _ => {}
        }
    }
    let avail = if mem_avail > 0 { mem_avail } else { mem_free };
    let used_kb = mem_total.saturating_sub(avail);
    let pct = if mem_total > 0 {
        ((used_kb as f64 / mem_total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
    } else {
        0
    };
    let swap_used_kb = swap_total.saturating_sub(swap_free);
    (
        used_kb / 1024,
        mem_total / 1024,
        pct,
        swap_used_kb / 1024,
        swap_total / 1024,
    )
}

/// Reads CPU/platform temperature from hwmon without touching discrete GPUs.
fn read_cpu_temp() -> Option<i32> {
    const PREFERRED: &[&str] = &["k10temp", "zenpower", "coretemp", "x86_pkg_temp"];
    const FALLBACK: &[&str] = &["acpitz", "thinkpad", "dell_smm"];

    let mut fallback: Option<i32> = None;
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(name) = fs::read_to_string(dir.join("name")) else {
            continue;
        };
        let name = name.trim();
        let is_preferred = PREFERRED.contains(&name);
        let is_fallback = FALLBACK.contains(&name);
        if !is_preferred && !is_fallback {
            continue;
        }
        let temp = read_hwmon_temp(&dir);
        if is_preferred && temp.is_some() {
            return temp;
        }
        if is_fallback && fallback.is_none() {
            fallback = temp;
        }
    }
    fallback
}

fn read_hwmon_temp(dir: &Path) -> Option<i32> {
    for idx in 1..=4 {
        let path = dir.join(format!("temp{idx}_input"));
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(milli) = raw.trim().parse::<i32>()
            && (1_000..=140_000).contains(&milli)
        {
            return Some((milli + 500) / 1000);
        }
    }
    None
}

/// Samples current CPU, memory, temperature, load average, and uptime.
pub fn sample(prev: &mut Option<CpuSample>) -> Stats {
    let cpu_pct = fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|text| parse_cpu_stat(&text))
        .map(|now| {
            let pct = prev.map_or(0, |old| cpu_percent(old, now));
            *prev = Some(now);
            pct
        })
        .unwrap_or(0);

    let (mem_used_mb, mem_total_mb, mem_pct, swap_used_mb, swap_total_mb) = fs::read_to_string("/proc/meminfo")
        .ok()
        .map(|text| parse_meminfo(&text))
        .unwrap_or((0, 0, 0, 0, 0));

    let load = fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|text| {
            let mut it = text.split_whitespace().filter_map(|w| w.parse::<f32>().ok());
            [
                it.next().unwrap_or(0.0),
                it.next().unwrap_or(0.0),
                it.next().unwrap_or(0.0),
            ]
        })
        .unwrap_or([0.0; 3]);

    let uptime_secs = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok())
        .map_or(0, |s| s.max(0.0) as u64);

    let temp_c = read_cpu_temp();

    Stats {
        cpu_pct,
        mem_pct,
        mem_used_mb,
        mem_total_mb,
        swap_used_mb,
        swap_total_mb,
        temp_c,
        load,
        uptime_secs,
    }
}

pub fn format_gib(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GiB", mb as f64 / 1024.0)
    } else {
        format!("{mb} MiB")
    }
}

pub fn format_uptime(secs: u64) -> String {
    let mins = secs / 60;
    let days = mins / (24 * 60);
    let hours = (mins / 60) % 24;
    let rem_mins = mins % 60;
    if days > 0 {
        format!("{days}d {hours}h {rem_mins}m")
    } else if hours > 0 {
        format!("{hours}h {rem_mins}m")
    } else {
        format!("{rem_mins}m")
    }
}

fn level_ink(stats: &Stats, theme: &Theme) -> Ink {
    let hot = stats.temp_c.is_some_and(|t| t >= 85);
    let warm = stats.temp_c.is_some_and(|t| t >= 75);
    if stats.cpu_pct >= 90 || stats.mem_pct >= 90 || hot {
        Ink::Error
    } else if stats.cpu_pct >= 75 || stats.mem_pct >= 80 || warm {
        Ink::Own(theme.colors.tertiary)
    } else {
        Ink::OnSurface
    }
}

/// Compact bar part showing CPU% and RAM%.
pub fn part(stats: &Stats, open: bool, vertical: bool, theme: &Theme, pad: Edges) -> El<Msg> {
    let ink = level_ink(stats, theme);
    let mut tip = format!(
        "CPU {}% \u{b7} RAM {} / {} ({}%)",
        stats.cpu_pct,
        format_gib(stats.mem_used_mb),
        format_gib(stats.mem_total_mb),
        stats.mem_pct,
    );
    if let Some(temp) = stats.temp_c {
        tip.push_str(&format!(" \u{b7} {temp}\u{b0}C"));
    }
    let children = if vertical {
        vec![
            El::icon("cpu").ink(ink),
            El::text(format!("{}%", stats.cpu_pct), Type::Small)
                .weight(600.0)
                .tabular()
                .ink(ink),
        ]
    } else {
        let label = format!("{}% \u{b7} {}%", stats.cpu_pct, stats.mem_pct);
        vec![
            El::icon("cpu").ink(ink),
            El::text(label, Type::Body).weight(500.0).tabular().ink(ink),
        ]
    };
    El::press(5.0, children, Some(Msg::SystemPopup))
        .selected(open)
        .key("system")
        .padding(pad)
        .height(Size::Fill(1.0))
        .tooltip(tip)
}

/// Detail popup card for CPU, memory, swap, temperature, load, and uptime.
pub fn view(stats: &Stats, theme: &Theme) -> El<Msg> {
    let sizes = &theme.sizes;
    let row = |label: &str, value: String, ink: Ink| {
        El::row(
            sizes.gap,
            vec![
                El::text(label, Type::Body)
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
                El::text(value, Type::Body).weight(600.0).tabular().ink(ink),
            ],
        )
        .align(Align::Center)
        .width(Size::Fill(1.0))
    };

    let cpu_ink = if stats.cpu_pct >= 90 {
        Ink::Error
    } else if stats.cpu_pct >= 75 {
        Ink::Own(theme.colors.tertiary)
    } else {
        Ink::OnSurface
    };
    let mem_ink = if stats.mem_pct >= 90 {
        Ink::Error
    } else if stats.mem_pct >= 80 {
        Ink::Own(theme.colors.tertiary)
    } else {
        Ink::OnSurface
    };

    let mut lines = vec![
        row("CPU", format!("{}%", stats.cpu_pct), cpu_ink),
        row(
            "Memory",
            format!(
                "{} / {} ({}%)",
                format_gib(stats.mem_used_mb),
                format_gib(stats.mem_total_mb),
                stats.mem_pct
            ),
            mem_ink,
        ),
    ];
    if stats.swap_total_mb > 0 {
        lines.push(row(
            "Swap",
            format!(
                "{} / {}",
                format_gib(stats.swap_used_mb),
                format_gib(stats.swap_total_mb)
            ),
            Ink::OnSurface,
        ));
    }
    if let Some(temp) = stats.temp_c {
        let temp_ink = if temp >= 85 {
            Ink::Error
        } else if temp >= 75 {
            Ink::Own(theme.colors.tertiary)
        } else {
            Ink::OnSurface
        };
        lines.push(row("CPU temp", format!("{temp}\u{b0}C"), temp_ink));
    }
    lines.push(row(
        "Load average",
        format!("{:.2}  {:.2}  {:.2}", stats.load[0], stats.load[1], stats.load[2]),
        Ink::OnSurface,
    ));
    lines.push(row("Uptime", format_uptime(stats.uptime_secs), Ink::OnSurface));

    let header = El::row(
        sizes.gap / 2.0,
        vec![
            El::icon("cpu").ink(Ink::Primary),
            El::text("System monitor", Type::Title)
                .weight(600.0)
                .width(Size::Fill(1.0)),
        ],
    )
    .align(Align::Center)
    .width(Size::Fill(1.0));

    let card = El::card(CardStyle::Outlined, None, sizes.gap * 0.65, lines)
        .padding(Edges::all(sizes.gap))
        .width(Size::Fill(1.0));

    El::column(sizes.gap, vec![header, card])
        .padding(Edges::all(sizes.pad))
        .width(Size::Fill(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_computes_cpu_percent() {
        let a = parse_cpu_stat("cpu  100 0 100 800 0 0 0 0 0 0\n").unwrap();
        let b = parse_cpu_stat("cpu  150 0 150 900 0 0 0 0 0 0\n").unwrap();
        assert_eq!(cpu_percent(a, b), 50);
    }

    #[test]
    fn parses_proc_meminfo_and_formats_uptime() {
        let sample = "MemTotal:       16777216 kB\nMemFree:         2097152 kB\nMemAvailable:    8388608 kB\nSwapTotal:       4194304 kB\nSwapFree:        3145728 kB\n";
        let (used, total, pct, sw_used, sw_total) = parse_meminfo(sample);
        assert_eq!((used, total, pct), (8192, 16384, 50));
        assert_eq!((sw_used, sw_total), (1024, 4096));
        assert_eq!(format_uptime(3665), "1h 1m");
        assert_eq!(format_uptime(90_060), "1d 1h 1m");
    }
}
