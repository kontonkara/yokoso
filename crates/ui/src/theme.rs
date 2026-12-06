//! The theme: Material 3 color roles made from a palette, and the tokens for
//! sizes, spacing, radii and type. Elements take every color and size from
//! here and hold none of their own.

use material_colors::{
    color::Rgb,
    dynamic_color::{DynamicScheme, MaterialDynamicColors as Roles},
    hct::Hct,
    scheme::variant::{
        SchemeContent, SchemeExpressive, SchemeFidelity, SchemeMonochrome, SchemeNeutral, SchemeTonalSpot,
        SchemeVibrant,
    },
};

use crate::{geometry::Color, motion::Motion};

/// How Material 3 turns a seed color into a scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
    TonalSpot,
    Vibrant,
    Expressive,
    Neutral,
    Monochrome,
    Fidelity,
    Content,
}

impl Variant {
    pub const ALL: [Variant; 7] = [
        Variant::TonalSpot,
        Variant::Vibrant,
        Variant::Expressive,
        Variant::Neutral,
        Variant::Monochrome,
        Variant::Fidelity,
        Variant::Content,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Variant::TonalSpot => "tonal spot",
            Variant::Vibrant => "vibrant",
            Variant::Expressive => "expressive",
            Variant::Neutral => "neutral",
            Variant::Monochrome => "monochrome",
            Variant::Fidelity => "fidelity",
            Variant::Content => "content",
        }
    }
}

/// Where the colors come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub seed: Color,
    pub variant: Variant,
    pub dark: bool,
    /// A base16 scheme, as stylix gives it: its roles come from it, `seed`
    /// the accent among them; none for Material's, made from `seed`.
    pub base16: Option<[Color; 16]>,
}

impl Default for Palette {
    /// The peach chosen on the mockup, dark.
    fn default() -> Self {
        Self {
            seed: Color::hex("#f3a17a").expect("a color"),
            variant: Variant::TonalSpot,
            dark: true,
            base16: None,
        }
    }
}

/// Material 3's color roles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub surface: Color,
    pub surface_container_lowest: Color,
    pub surface_container_low: Color,
    pub surface_container: Color,
    pub surface_container_high: Color,
    pub surface_container_highest: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary: Color,
    pub on_secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub tertiary: Color,
    pub on_tertiary: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,
    pub error: Color,
    pub on_error: Color,
    pub error_container: Color,
    pub on_error_container: Color,
    pub outline: Color,
    pub outline_variant: Color,
    pub inverse_surface: Color,
    pub inverse_on_surface: Color,
    pub inverse_primary: Color,
    pub shadow: Color,
    pub scrim: Color,
}

impl Colors {
    pub fn from(palette: &Palette) -> Self {
        if let Some(base) = &palette.base16 {
            return Self::base16(base, palette.seed);
        }
        let [r, g, b, _] = palette.seed.0;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let hct = Hct::new(Rgb {
            red: byte(r),
            green: byte(g),
            blue: byte(b),
        });
        let dark = palette.dark;
        let scheme: DynamicScheme = match palette.variant {
            Variant::TonalSpot => SchemeTonalSpot::new(hct, dark, None).scheme,
            Variant::Vibrant => SchemeVibrant::new(hct, dark, None).scheme,
            Variant::Expressive => SchemeExpressive::new(hct, dark, None).scheme,
            Variant::Neutral => SchemeNeutral::new(hct, dark, None).scheme,
            Variant::Monochrome => SchemeMonochrome::new(hct, dark, None).scheme,
            Variant::Fidelity => SchemeFidelity::new(hct, dark, None).scheme,
            Variant::Content => SchemeContent::new(hct, dark, None).scheme,
        };
        let c = |role| {
            let rgb = scheme.get_rgb(role);
            Color([
                f32::from(rgb.red) / 255.0,
                f32::from(rgb.green) / 255.0,
                f32::from(rgb.blue) / 255.0,
                1.0,
            ])
        };
        Self {
            surface: c(Roles::surface()),
            surface_container_lowest: c(Roles::surface_container_lowest()),
            surface_container_low: c(Roles::surface_container_low()),
            surface_container: c(Roles::surface_container()),
            surface_container_high: c(Roles::surface_container_high()),
            surface_container_highest: c(Roles::surface_container_highest()),
            on_surface: c(Roles::on_surface()),
            on_surface_variant: c(Roles::on_surface_variant()),
            primary: c(Roles::primary()),
            on_primary: c(Roles::on_primary()),
            primary_container: c(Roles::primary_container()),
            on_primary_container: c(Roles::on_primary_container()),
            secondary: c(Roles::secondary()),
            on_secondary: c(Roles::on_secondary()),
            secondary_container: c(Roles::secondary_container()),
            on_secondary_container: c(Roles::on_secondary_container()),
            tertiary: c(Roles::tertiary()),
            on_tertiary: c(Roles::on_tertiary()),
            tertiary_container: c(Roles::tertiary_container()),
            on_tertiary_container: c(Roles::on_tertiary_container()),
            error: c(Roles::error()),
            on_error: c(Roles::on_error()),
            error_container: c(Roles::error_container()),
            on_error_container: c(Roles::on_error_container()),
            outline: c(Roles::outline()),
            outline_variant: c(Roles::outline_variant()),
            inverse_surface: c(Roles::inverse_surface()),
            inverse_on_surface: c(Roles::inverse_on_surface()),
            inverse_primary: c(Roles::inverse_primary()),
            shadow: c(Roles::shadow()),
            scrim: c(Roles::scrim()),
        }
    }

    /// The roles from a base16 scheme, `accent` the primary: its background
    /// and the steps up to the selection color for surfaces, its text and
    /// a dimmer one, red for errors, cyan for the third.
    pub fn base16(base: &[Color; 16], accent: Color) -> Self {
        let (bg, darker, selection, comments) = (base[0x0], base[0x1], base[0x2], base[0x3]);
        let text = base[0x5];
        let (red, cyan) = (base[0x8], base[0xC]);
        let opaque = |color: Color| Color([color.0[0], color.0[1], color.0[2], 1.0]);
        let mix = |a: Color, b: Color, at: f32| opaque(a.mix(b, at));
        Self {
            surface: bg,
            surface_container_lowest: darker,
            surface_container_low: mix(bg, selection, 0.2),
            surface_container: mix(bg, selection, 0.4),
            surface_container_high: mix(bg, selection, 0.7),
            surface_container_highest: selection,
            on_surface: text,
            on_surface_variant: mix(text, bg, 0.12),
            primary: accent,
            on_primary: bg,
            primary_container: mix(bg, accent, 0.2),
            on_primary_container: mix(accent, text, 0.6),
            secondary: mix(accent, text, 0.4),
            on_secondary: bg,
            secondary_container: mix(mix(bg, selection, 0.7), accent, 0.15),
            on_secondary_container: text,
            tertiary: cyan,
            on_tertiary: bg,
            tertiary_container: mix(bg, cyan, 0.2),
            on_tertiary_container: mix(cyan, text, 0.6),
            error: red,
            on_error: bg,
            error_container: mix(bg, red, 0.2),
            on_error_container: text,
            outline: comments,
            outline_variant: selection,
            inverse_surface: text,
            inverse_on_surface: bg,
            inverse_primary: mix(accent, bg, 0.4),
            shadow: Color([0.0, 0.0, 0.0, 1.0]),
            scrim: Color([0.0, 0.0, 0.0, 1.0]),
        }
    }
}

/// How much space things take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Comfortable,
}

/// Sizes, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// Cards, panels, the bar: as niri's windows by default.
    pub radius: f32,
    /// What sits inside them: rows, tiles, fields.
    pub radius_inner: f32,
    /// Between things side by side.
    pub gap: f32,
    /// Inside a card or a panel, at its edge.
    pub pad: f32,
    /// A button's, a field's, a row's height.
    pub control: f32,
    pub icon: f32,
    pub focus_ring: f32,
    /// Type.
    pub body: f32,
    pub label: f32,
    pub small: f32,
    pub title: f32,
    pub headline: f32,
}

impl Sizes {
    pub fn new(density: Density) -> Self {
        let (gap, pad, control) = match density {
            Density::Compact => (8.0, 12.0, 32.0),
            Density::Normal => (12.0, 16.0, 40.0),
            Density::Comfortable => (16.0, 22.0, 48.0),
        };
        Self {
            radius: 8.0,
            radius_inner: 4.0,
            gap,
            pad,
            control,
            icon: 20.0,
            focus_ring: 2.0,
            body: 14.0,
            label: 13.0,
            small: 12.0,
            title: 16.0,
            headline: 22.0,
        }
    }
}

/// How strongly a state shows on a color, as Material 3 has it.
pub mod state {
    pub const HOVER: f32 = 0.08;
    pub const FOCUS: f32 = 0.10;
    pub const PRESS: f32 = 0.10;
    pub const DRAG: f32 = 0.16;
    /// A disabled element's content, and its container.
    pub const DISABLED_CONTENT: f32 = 0.38;
    pub const DISABLED_CONTAINER: f32 = 0.12;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub palette: Palette,
    pub colors: Colors,
    pub density: Density,
    pub sizes: Sizes,
    pub motion: Motion,
    /// Optional font family name; None uses the system sans-serif.
    pub font: Option<String>,
    /// Surface background opacity (0.3 to 1.0).
    pub opacity: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self::new(Palette::default(), Density::default(), Motion::default())
    }
}

impl Theme {
    pub fn new(palette: Palette, density: Density, motion: Motion) -> Self {
        Self {
            colors: Colors::from(&palette),
            sizes: Sizes::new(density),
            palette,
            density,
            motion,
            font: None,
            opacity: 1.0,
        }
    }

    /// `layer` over `base`, `amount` of it: hover and press on a color.
    pub fn over(base: Color, layer: Color, amount: f32) -> Color {
        let mixed = base.mix(Color([layer.0[0], layer.0[1], layer.0[2], base.0[3]]), amount);
        Color([mixed.0[0], mixed.0[1], mixed.0[2], base.0[3]])
    }
}

/// Extracts a Material 3 seed color from premultiplied RGBA pixels using 5-bit
/// RGB clustering and HCT hue/chroma scoring (matching Material Color Utilities).
/// Returns `None` if no pixel has enough chroma (e.g. a pure grayscale image).
pub fn seed_from_rgba(rgba: &[u8]) -> Option<Color> {
    use std::collections::HashMap;

    const CUTOFF_CHROMA: f64 = 5.0;
    const CUTOFF_EXCITED: f64 = 0.01;
    const TARGET_CHROMA: f64 = 48.0;
    const WEIGHT_PROPORTION: f64 = 0.7;
    const WEIGHT_CHROMA_ABOVE: f64 = 0.3;
    const WEIGHT_CHROMA_BELOW: f64 = 0.1;

    #[derive(Default)]
    struct Bucket {
        count: u32,
        r: u64,
        g: u64,
        b: u64,
    }

    let mut buckets: HashMap<(u8, u8, u8), Bucket> = HashMap::new();
    let stride = (rgba.len() / 4 / 4096).max(1);
    for (idx, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if idx % stride != 0 {
            continue;
        }
        let a = px[3];
        if a < 128 {
            continue;
        }
        let (r, g, b) = if a >= 250 {
            (px[0], px[1], px[2])
        } else {
            let unpre = |c: u8| ((u32::from(c) * 255) / u32::from(a)).min(255) as u8;
            (unpre(px[0]), unpre(px[1]), unpre(px[2]))
        };
        let entry = buckets.entry((r >> 3, g >> 3, b >> 3)).or_default();
        entry.count += 1;
        entry.r += u64::from(r);
        entry.g += u64::from(g);
        entry.b += u64::from(b);
    }
    if buckets.is_empty() {
        return None;
    }

    let mut hue_pop = [0u64; 360];
    let mut total_pop = 0u64;
    let mut clusters: Vec<(Hct, Rgb)> = Vec::with_capacity(buckets.len());
    for bucket in buckets.into_values() {
        let count_u64 = u64::from(bucket.count);
        let rgb = Rgb {
            red: (bucket.r / count_u64) as u8,
            green: (bucket.g / count_u64) as u8,
            blue: (bucket.b / count_u64) as u8,
        };
        let hct = Hct::new(rgb);
        let hue = (hct.get_hue().floor() as i32).rem_euclid(360) as usize;
        hue_pop[hue] += count_u64;
        total_pop += count_u64;
        clusters.push((hct, rgb));
    }
    if total_pop == 0 {
        return None;
    }

    let mut excited = [0.0f64; 360];
    for (hue, &pop) in hue_pop.iter().enumerate() {
        if pop == 0 {
            continue;
        }
        let prop = pop as f64 / total_pop as f64;
        for delta in -14..=15 {
            let neighbor = (hue as i32 + delta).rem_euclid(360) as usize;
            excited[neighbor] += prop;
        }
    }

    let mut best: Option<(f64, Rgb)> = None;
    for (hct, rgb) in clusters {
        let chroma = hct.get_chroma();
        if chroma < CUTOFF_CHROMA {
            continue;
        }
        let hue = (hct.get_hue().round() as i32).rem_euclid(360) as usize;
        let prop = excited[hue];
        if prop < CUTOFF_EXCITED {
            continue;
        }
        let proportion_score = prop * 100.0 * WEIGHT_PROPORTION;
        let chroma_weight = if chroma < TARGET_CHROMA {
            WEIGHT_CHROMA_BELOW
        } else {
            WEIGHT_CHROMA_ABOVE
        };
        let score = proportion_score + (chroma - TARGET_CHROMA) * chroma_weight;
        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, rgb));
        }
    }

    best.map(|(_, rgb)| {
        Color([
            f32::from(rgb.red) / 255.0,
            f32::from(rgb.green) / 255.0,
            f32::from(rgb.blue) / 255.0,
            1.0,
        ])
    })
}

/// Extracts a Material 3 seed color from a loaded [`crate::picture::Picture`].
pub fn seed_from_picture(picture: &crate::picture::Picture) -> Option<Color> {
    seed_from_rgba(&picture.pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color) -> f32 {
        let channel = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b, _] = color.0;
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn dark_is_dark_and_light_is_light() {
        let dark = Colors::from(&Palette::default());
        let light = Colors::from(&Palette {
            dark: false,
            ..Palette::default()
        });
        assert!(luminance(dark.surface) < 0.05);
        assert!(luminance(light.surface) > 0.8);
    }

    #[test]
    fn what_is_written_on_a_role_reads_on_it() {
        for variant in Variant::ALL {
            for dark in [true, false] {
                let colors = Colors::from(&Palette {
                    variant,
                    dark,
                    ..Palette::default()
                });
                for (on, under) in [
                    (colors.on_surface, colors.surface),
                    (colors.on_primary, colors.primary),
                    (colors.on_primary_container, colors.primary_container),
                    (colors.on_secondary_container, colors.secondary_container),
                ] {
                    assert!(contrast(on, under) >= 4.5, "{variant:?} dark={dark}");
                }
            }
        }
    }

    fn scheme(hexes: [&str; 16]) -> [Color; 16] {
        hexes.map(|hex| Color::hex(hex).unwrap())
    }

    /// Catppuccin Mocha and Latte, as base16 has them.
    const MOCHA: [&str; 16] = [
        "#1e1e2e", "#181825", "#313244", "#45475a", "#585b70", "#cdd6f4", "#f5e0dc", "#b4befe", "#f38ba8", "#fab387",
        "#f9e2af", "#a6e3a1", "#94e2d5", "#89b4fa", "#cba6f7", "#f2cdcd",
    ];
    const LATTE: [&str; 16] = [
        "#eff1f5", "#e6e9ef", "#ccd0da", "#bcc0cc", "#acb0be", "#4c4f69", "#dc8a78", "#7287fd", "#d20f39", "#fe640b",
        "#df8e1d", "#40a02b", "#179299", "#1e66f5", "#8839ef", "#dd7878",
    ];

    #[test]
    fn a_base16_scheme_gives_its_own_colors_and_text_reads_on_them() {
        for (hexes, accent) in [(MOCHA, 0x9), (LATTE, 0xD)] {
            let base = scheme(hexes);
            let colors = Colors::from(&Palette {
                seed: base[accent],
                base16: Some(base),
                ..Palette::default()
            });
            assert_eq!(colors.surface, base[0]);
            assert_eq!(colors.primary, base[accent]);
            assert_eq!(colors.on_surface, base[5]);
            for (on, under) in [
                (colors.on_surface, colors.surface),
                (colors.on_surface, colors.surface_container),
                (colors.on_surface, colors.surface_container_highest),
                (colors.on_secondary_container, colors.secondary_container),
                (colors.on_error_container, colors.error_container),
            ] {
                assert!(contrast(on, under) >= 4.5, "{hexes:?}: {on:?} on {under:?}");
            }
            // Dimmer text and the primary on the plain surface: still read.
            assert!(
                contrast(colors.on_surface_variant, colors.surface) >= 4.5,
                "{hexes:?}: {}",
                contrast(colors.on_surface_variant, colors.surface)
            );
            assert!(contrast(colors.primary, colors.surface) >= 3.0);
        }
    }
    #[test]
    fn density_changes_spacing_not_radii() {
        let compact = Sizes::new(Density::Compact);
        let comfy = Sizes::new(Density::Comfortable);
        assert!(compact.gap < comfy.gap && compact.control < comfy.control);
        assert_eq!(compact.radius, comfy.radius);
    }

    #[test]
    fn extracts_vivid_seed_from_rgba_and_skips_grayscale() {
        // 80% dark neutral background + 20% vivid teal accent should pick teal.
        let mut pixels = Vec::with_capacity(100 * 4);
        for i in 0..100 {
            if i < 80 {
                pixels.extend_from_slice(&[24, 24, 28, 255]);
            } else {
                pixels.extend_from_slice(&[20, 190, 180, 255]);
            }
        }
        let seed = seed_from_rgba(&pixels).expect("vivid teal extracted");
        assert!(seed.0[1] > 0.6 && seed.0[2] > 0.6 && seed.0[0] < 0.2, "{seed:?}");

        // Pure grayscale image returns None so caller falls back cleanly.
        let gray: Vec<u8> = [60u8, 60, 60, 255].repeat(64);
        assert!(seed_from_rgba(&gray).is_none());
    }
}
