//! Weather bar module and popup card: shows current icon and temperature on the
//! bar, and opens a compact conditions + 4-day forecast popup on click.

use chrono::NaiveDate;
use yokoso_ui::{
    el::{Align, Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;
use crate::weather::{self, Report};

/// Popup card width in logical pixels.
pub const WIDTH: f32 = 280.0;

/// Bar pill: icon + temperature (`18°`).
pub fn part(
    report: Option<&Report>,
    fahrenheit: bool,
    open: bool,
    vertical: bool,
    theme: &Theme,
    pad: Edges,
) -> El<Msg> {
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.55));
    let (icon_name, label, tip) = match report {
        Some(r) => {
            let temp = weather::format_temp(r.temp_c, fahrenheit);
            let feels = weather::format_temp(r.feels_c, fahrenheit);
            let desc = weather::describe(r.code);
            let tip = format!(
                "{desc} \u{b7} {temp} (feels {feels}) \u{b7} {}% humidity \u{b7} {:.0} km/h",
                r.humidity, r.wind_kmh
            );
            (weather::icon(r.code, r.is_day), temp, tip)
        }
        None => (
            "cloud",
            "--\u{00b0}".into(),
            "Weather (click to configure or refresh)".into(),
        ),
    };
    El::press(
        5.0,
        vec![
            El::icon(icon_name).ink(if report.is_some() { Ink::OnSurface } else { faint }),
            El::text(label, if vertical { Type::Small } else { Type::Body })
                .weight(600.0)
                .tabular()
                .ink(if report.is_some() { Ink::OnSurface } else { faint }),
        ],
        Some(Msg::WeatherPopup),
    )
    .selected(open)
    .key("weather")
    .padding(pad)
    .height(Size::Fill(1.0))
    .tooltip(tip)
}

/// Weather popup body: current conditions, stats, and 4-day forecast.
pub fn view(report: Option<&Report>, fahrenheit: bool, has_coords: bool, theme: &Theme) -> El<Msg> {
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.6));
    let unit_suffix = if fahrenheit { "F" } else { "C" };
    let head = El::row(
        8.0,
        vec![
            El::text("Weather", Type::Title).weight(600.0).width(Size::Fill(1.0)),
            El::press(
                0.0,
                vec![El::icon("reset").ink(faint)],
                has_coords.then_some(Msg::WeatherRefresh),
            )
            .padding(Edges::all(6.0))
            .tooltip("Refresh weather")
            .key("weather-refresh"),
        ],
    )
    .align(Align::Center)
    .width(Size::Fill(1.0));

    let mut rows = vec![head];
    match report {
        Some(r) => {
            let temp = format!("{}{unit_suffix}", weather::format_temp(r.temp_c, fahrenheit));
            let feels = weather::format_temp(r.feels_c, fahrenheit);
            let desc = weather::describe(r.code);
            rows.push(
                El::row(
                    12.0,
                    vec![
                        El::icon(weather::icon(r.code, r.is_day))
                            .ink(Ink::Primary)
                            .width(Size::Fixed(34.0))
                            .height(Size::Fixed(34.0)),
                        El::column(
                            2.0,
                            vec![
                                El::text(temp, Type::Headline).weight(600.0).tabular(),
                                El::text(desc, Type::Body).ink(Ink::OnSurfaceVariant),
                            ],
                        )
                        .width(Size::Fill(1.0)),
                    ],
                )
                .align(Align::Center)
                .padding(Edges::xy(0.0, 4.0))
                .width(Size::Fill(1.0)),
            );
            rows.push(
                El::text(
                    format!(
                        "Feels {feels} \u{b7} Humidity {}% \u{b7} Wind {:.0} km/h",
                        r.humidity, r.wind_kmh
                    ),
                    Type::Small,
                )
                .ink(faint),
            );
            if !r.days.is_empty() {
                rows.push(
                    El::block(Ink::Own(theme.colors.outline_variant), 0.5)
                        .width(Size::Fill(1.0))
                        .height(Size::Fixed(1.0)),
                );
                for (idx, day) in r.days.iter().enumerate() {
                    let day_name = if idx == 0 {
                        "Today".to_owned()
                    } else {
                        NaiveDate::parse_from_str(&day.date, "%Y-%m-%d")
                            .map(|d| d.format("%a %-d").to_string())
                            .unwrap_or_else(|_| day.date.clone())
                    };
                    let hi = weather::format_temp(day.max_c, fahrenheit);
                    let lo = weather::format_temp(day.min_c, fahrenheit);
                    rows.push(
                        El::row(
                            8.0,
                            vec![
                                El::text(day_name, Type::Body).width(Size::Fixed(72.0)),
                                El::icon(weather::icon(day.code, true)).ink(Ink::OnSurfaceVariant),
                                El::text(weather::describe(day.code), Type::Small)
                                    .ink(faint)
                                    .ellipsis()
                                    .width(Size::Fill(1.0)),
                                El::text(format!("{lo} / {hi}"), Type::Label).tabular().weight(600.0),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                    );
                }
            }
        }
        None if !has_coords => {
            rows.push(
                El::text(
                    "Set bar.weather.latitude and longitude (or night.latitude/longitude) to fetch local weather.",
                    Type::Small,
                )
                .ink(faint)
                .width(Size::Fill(1.0)),
            );
        }
        None => {
            rows.push(El::text("Fetching weather\u{2026}", Type::Small).ink(faint));
        }
    }

    El::column(10.0, rows).padding(Edges::all(14.0)).fill()
}
