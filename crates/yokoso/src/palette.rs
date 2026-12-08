//! Palette export and external theme synchronization: writes the active
//! Material 3 / base16 colors to `$XDG_STATE_HOME/yokoso/palette.{json,css}`
//! whenever the theme changes, builds optional niri border colors, and runs an
//! optional user hook command.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Map, Value};
use yokoso_ui::{Color, theme::Theme};

use crate::niri::BorderColors;

/// Formats `color` as lowercase `#rrggbb`.
pub fn hex(color: Color) -> String {
    let [r, g, b, _] = color.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Every Material 3 role in `theme`, as `(snake_case_name, Color)`.
fn roles(theme: &Theme) -> [(&'static str, Color); 31] {
    let c = &theme.colors;
    [
        ("surface", c.surface),
        ("surface_container_lowest", c.surface_container_lowest),
        ("surface_container_low", c.surface_container_low),
        ("surface_container", c.surface_container),
        ("surface_container_high", c.surface_container_high),
        ("surface_container_highest", c.surface_container_highest),
        ("on_surface", c.on_surface),
        ("on_surface_variant", c.on_surface_variant),
        ("primary", c.primary),
        ("on_primary", c.on_primary),
        ("primary_container", c.primary_container),
        ("on_primary_container", c.on_primary_container),
        ("secondary", c.secondary),
        ("on_secondary", c.on_secondary),
        ("secondary_container", c.secondary_container),
        ("on_secondary_container", c.on_secondary_container),
        ("tertiary", c.tertiary),
        ("on_tertiary", c.on_tertiary),
        ("tertiary_container", c.tertiary_container),
        ("on_tertiary_container", c.on_tertiary_container),
        ("error", c.error),
        ("on_error", c.on_error),
        ("error_container", c.error_container),
        ("on_error_container", c.on_error_container),
        ("outline", c.outline),
        ("outline_variant", c.outline_variant),
        ("inverse_surface", c.inverse_surface),
        ("inverse_on_surface", c.inverse_on_surface),
        ("inverse_primary", c.inverse_primary),
        ("shadow", c.shadow),
        ("scrim", c.scrim),
    ]
}

/// Structured JSON representation of `theme`'s active palette.
pub fn value(theme: &Theme) -> Value {
    let mut map = Map::new();
    map.insert("dark".into(), Value::Bool(theme.palette.dark));
    map.insert("seed".into(), Value::String(hex(theme.palette.seed)));
    for (name, color) in roles(theme) {
        map.insert(name.into(), Value::String(hex(color)));
    }
    Value::Object(map)
}

/// Pretty-printed `palette.json` contents.
pub fn json(theme: &Theme) -> String {
    let mut out = serde_json::to_string_pretty(&value(theme)).unwrap_or_else(|_| "{}".into());
    out.push('\n');
    out
}

/// CSS custom properties (`palette.css`) for external apps and user stylesheets.
pub fn css(theme: &Theme) -> String {
    let mut out = String::from("/* Written by yokoso: changes here will be overwritten. */\n:root {\n");
    out.push_str(&format!("    --yokoso-seed: {};\n", hex(theme.palette.seed)));
    for (name, color) in roles(theme) {
        let css_name = name.replace('_', "-");
        out.push_str(&format!("    --yokoso-{css_name}: {};\n", hex(color)));
    }
    out.push_str("}\n");
    out
}

/// Directory where `palette.json` and `palette.css` live (`$XDG_STATE_HOME/yokoso`).
pub fn dir() -> PathBuf {
    crate::notes::Store::path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Active, inactive, and urgent window border colors derived from `theme`.
pub fn border_colors(theme: &Theme) -> BorderColors {
    BorderColors {
        active: hex(theme.colors.primary),
        inactive: hex(theme.colors.outline_variant),
        urgent: hex(theme.colors.error),
    }
}

/// Atomically writes `palette.json` and `palette.css` into `$XDG_STATE_HOME/yokoso`
/// when their content changed. Returns `true` if either file was updated.
pub fn export(theme: &Theme) -> bool {
    export_to(&dir(), theme)
}

fn export_to(dir: &Path, theme: &Theme) -> bool {
    let json_changed = write_if_changed(&dir.join("palette.json"), &json(theme));
    let css_changed = write_if_changed(&dir.join("palette.css"), &css(theme));
    json_changed || css_changed
}

fn write_if_changed(path: &Path, body: &str) -> bool {
    if std::fs::read_to_string(path).is_ok_and(|now| now == body) {
        return false;
    }
    let tmp = path.with_extension("tmp");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&tmp, body))
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(error) = &written {
        tracing::warn!(%error, path = %path.display(), "palette file not written");
    }
    written.is_ok()
}

/// Runs `command` asynchronously via `sh -c` with exported palette paths and
/// core theme colors in the environment.
pub fn run_hook(command: &str, theme: &Theme) {
    let command = command.trim().to_owned();
    if command.is_empty() {
        return;
    }
    let state = dir();
    let envs = [
        (
            "YOKOSO_PALETTE_JSON",
            state.join("palette.json").to_string_lossy().into_owned(),
        ),
        (
            "YOKOSO_PALETTE_CSS",
            state.join("palette.css").to_string_lossy().into_owned(),
        ),
        ("YOKOSO_THEME", if theme.palette.dark { "dark" } else { "light" }.into()),
        ("YOKOSO_SEED", hex(theme.palette.seed)),
        ("YOKOSO_PRIMARY", hex(theme.colors.primary)),
        ("YOKOSO_SURFACE", hex(theme.colors.surface)),
        ("YOKOSO_ON_SURFACE", hex(theme.colors.on_surface)),
        ("YOKOSO_ERROR", hex(theme.colors.error)),
        ("YOKOSO_OUTLINE", hex(theme.colors.outline)),
    ];
    let _ = std::thread::Builder::new().name("palette-hook".into()).spawn(move || {
        match Command::new("sh").arg("-c").arg(&command).envs(envs).status() {
            Ok(status) if status.success() => {}
            Ok(status) => tracing::warn!(%status, command = %command, "palette hook exited non-zero"),
            Err(error) => tracing::warn!(%error, command = %command, "palette hook failed to start"),
        }
    });
}

#[cfg(test)]
mod tests {
    use yokoso_ui::{
        motion::Motion,
        theme::{Density, Palette, Theme},
    };

    use super::*;

    fn dark_theme() -> Theme {
        Theme::new(Palette::default(), Density::Normal, Motion::default())
    }

    #[test]
    fn json_and_css_export_all_roles_and_are_idempotent() {
        let dir = std::env::temp_dir().join(format!("yokoso-palette-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let theme = dark_theme();

        assert!(export_to(&dir, &theme), "first export writes both files");
        assert!(!export_to(&dir, &theme), "identical theme skips rewrite");

        let json_text = std::fs::read_to_string(dir.join("palette.json")).unwrap();
        let parsed: Value = serde_json::from_str(&json_text).unwrap();
        assert_eq!(parsed["dark"], Value::Bool(true));
        assert_eq!(parsed["seed"], Value::String(hex(theme.palette.seed)));
        assert_eq!(parsed["primary"], Value::String(hex(theme.colors.primary)));
        assert_eq!(
            parsed["surface_container_high"],
            Value::String(hex(theme.colors.surface_container_high))
        );
        assert_eq!(parsed.as_object().unwrap().len(), 33);

        let css_text = std::fs::read_to_string(dir.join("palette.css")).unwrap();
        assert!(css_text.contains(":root {"));
        assert!(css_text.contains(&format!("--yokoso-primary: {};", hex(theme.colors.primary))));
        assert!(css_text.contains(&format!(
            "--yokoso-surface-container-high: {};",
            hex(theme.colors.surface_container_high)
        )));

        // Switching to light mode triggers a rewrite.
        let light = Theme::new(
            Palette {
                dark: false,
                ..Palette::default()
            },
            Density::Normal,
            Motion::default(),
        );
        assert!(export_to(&dir, &light));
        let light_json: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("palette.json")).unwrap()).unwrap();
        assert_eq!(light_json["dark"], Value::Bool(false));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn border_colors_match_theme_roles() {
        let theme = dark_theme();
        let borders = border_colors(&theme);
        assert_eq!(borders.active, hex(theme.colors.primary));
        assert_eq!(borders.inactive, hex(theme.colors.outline_variant));
        assert_eq!(borders.urgent, hex(theme.colors.error));
    }
}
