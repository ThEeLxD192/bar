//! Colors, sizes and fonts: Theme.qml of the Quickshell bar.
//!
//! Colors follow the palette generated from the wallpaper
//! (`$XDG_STATE_HOME/wallpaper-theme/colors.json`, written by
//! set-wallpaper.sh); without it, or for a role it lacks, every color falls
//! back to its Catppuccin Mocha value. The file is watched: a new wallpaper
//! recolors the bar by itself.

use egui::Color32;
use egui::FontFamily;
use egui::FontId;
use std::collections::HashMap;
use std::path::PathBuf;

// Font sizes, in points as in Theme.qml (`px` converts them).
pub const FONT_CAPTION: f32 = 7.0;
pub const FONT_SMALL: f32 = 8.0;
pub const FONT_NORMAL: f32 = 9.0;
pub const FONT_MEDIUM: f32 = 10.0;
pub const FONT_LARGE: f32 = 12.0;
pub const ICON_SMALL: f32 = 11.0;
pub const ICON_MEDIUM: f32 = 12.0;
pub const ICON: f32 = 13.0;
pub const ICON_LARGE: f32 = 14.0;
pub const ICON_XL: f32 = 16.0;
pub const ICON_XXL: f32 = 18.0;
pub const ICON_ART: f32 = 24.0;

// Dimensions, in pixels.
pub const PILL_HEIGHT: f32 = 28.0;
pub const PILL_RADIUS: f32 = 8.0;
pub const POPUP_RADIUS: f32 = 12.0;
pub const POPUP_PADDING: f32 = 12.0;
pub const BAR_HEIGHT: u32 = 34;

/// Points (Qt) to pixels (egui, 96 DPI).
pub fn px(points: f32) -> f32 {
    egui_wayland::theme::pt(points)
}

/// The bar's font (JetBrainsMono Nerd Font), `points` in Qt's points.
pub fn font(points: f32) -> FontId {
    FontId::new(px(points), FontFamily::Proportional)
}

pub fn bold(points: f32) -> FontId {
    FontId::new(px(points), FontFamily::Name(egui_wayland::theme::BOLD.into()))
}

/// Brand color: does not follow the wallpaper.
pub const SPOTIFY_GREEN: Color32 = Color32::from_rgb(0x1e, 0xd7, 0x60);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub crust: Color32,
    pub mantle: Color32,
    pub base: Color32,
    pub surface0: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub subtext0: Color32,
    pub text: Color32,
    pub rosewater: Color32,
    pub mauve: Color32,
    pub pink: Color32,
    pub accent_fill: Color32,
    pub accent_fill_secondary: Color32,
    pub on_accent: Color32,
    pub active_surface: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub red: Color32,
    pub yellow: Color32,
    pub media_pill: Color32,
    pub media_pill_hover: Color32,
    pub media_art_placeholder: Color32,
}

/// Qt.tint: `over` with `amount` opacity on top of `base`.
pub fn tint(base: Color32, over: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 * (1.0 - amount) + b as f32 * amount).round() as u8;
    // Color32 keeps premultiplied components: mix the plain ones.
    let (b, o) = (base.to_srgba_unmultiplied(), over.to_srgba_unmultiplied());
    Color32::from_rgba_unmultiplied(mix(b[0], o[0]), mix(b[1], o[1]), mix(b[2], o[2]), mix(b[3], o[3]))
}

/// `c` with opacity `alpha` (0-1).
pub fn alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn hex(value: &str) -> Option<Color32> {
    let v = value.strip_prefix('#')?;
    // ASCII only: slicing a multi-byte character would panic.
    if v.len() != 6 || !v.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&v[i..i + 2], 16).ok();
    Some(Color32::from_rgb(c(0)?, c(2)?, c(4)?))
}

pub fn palette_file() -> PathBuf {
    let state = std::env::var("XDG_STATE_HOME")
        .unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    PathBuf::from(state).join("wallpaper-theme/colors.json")
}

impl Theme {
    /// The current palette file's colors (the defaults without it).
    pub fn load() -> Theme {
        let palette: HashMap<String, String> = std::fs::read_to_string(palette_file())
            .ok()
            .and_then(|t| serde_json::from_str::<HashMap<String, serde_json::Value>>(&t).ok())
            .map(|m| m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect())
            .unwrap_or_default();
        Theme::from_palette(&palette)
    }

    fn from_palette(p: &HashMap<String, String>) -> Theme {
        let get = |role: &str| p.get(role).and_then(|v| hex(v));
        let pick = |role: &str, fallback: &str| get(role).unwrap_or_else(|| hex(fallback).unwrap());
        // The accent mixed into the generated surfaces; not into the fallbacks.
        let accent = get("accent_text").or_else(|| get("primary"));
        let surface = |role: &str, fallback: &str| match (get(role), accent) {
            (Some(v), Some(a)) => tint(v, a, 0.08),
            (Some(v), None) => v,
            (None, _) => hex(fallback).unwrap(),
        };
        let or = |role: &str, second: &str, fallback: &str| get(role).or_else(|| get(second)).unwrap_or_else(|| hex(fallback).unwrap());
        Theme {
            crust: surface("surface_container_lowest", "#11111b"),
            mantle: surface("surface_container_low", "#181825"),
            base: surface("surface_container", "#1e1e2e"),
            surface0: surface("surface_container_highest", "#313244"),
            surface1: surface("outline_variant", "#45475a"),
            surface2: surface("outline_variant_light", "#585b70"),
            subtext0: pick("on_surface_variant", "#a6adc8"),
            text: pick("on_surface", "#cdd6f4"),
            rosewater: pick("tertiary", "#f5e0dc"),
            mauve: or("accent_text", "primary", "#cba6f7"),
            pink: or("secondary_text", "secondary", "#f5c2e7"),
            accent_fill: or("accent_fill", "primary", "#cba6f7"),
            accent_fill_secondary: or("secondary_fill", "secondary", "#f5c2e7"),
            on_accent: or("on_accent_fill", "on_primary", "#11111b"),
            active_surface: surface("surface_container_high", "#252538"),
            blue: pick("blue", "#89b4fa"),
            green: pick("green", "#a6e3a1"),
            red: pick("red", "#f38ba8"),
            yellow: pick("yellow", "#f9e2af"),
            media_pill: surface("surface_container_lowest", "#09090d"),
            media_pill_hover: surface("surface_container", "#202027"),
            media_art_placeholder: surface("surface_container_high", "#25252d"),
        }
    }

    /// Every color `t` of the way from `self` to `to` (the palette fade).
    pub fn lerp(&self, to: &Theme, t: f32) -> Theme {
        let l = |a: Color32, b: Color32| tint(a, b, t.clamp(0.0, 1.0));
        Theme {
            crust: l(self.crust, to.crust),
            mantle: l(self.mantle, to.mantle),
            base: l(self.base, to.base),
            surface0: l(self.surface0, to.surface0),
            surface1: l(self.surface1, to.surface1),
            surface2: l(self.surface2, to.surface2),
            subtext0: l(self.subtext0, to.subtext0),
            text: l(self.text, to.text),
            rosewater: l(self.rosewater, to.rosewater),
            mauve: l(self.mauve, to.mauve),
            pink: l(self.pink, to.pink),
            accent_fill: l(self.accent_fill, to.accent_fill),
            accent_fill_secondary: l(self.accent_fill_secondary, to.accent_fill_secondary),
            on_accent: l(self.on_accent, to.on_accent),
            active_surface: l(self.active_surface, to.active_surface),
            blue: l(self.blue, to.blue),
            green: l(self.green, to.green),
            red: l(self.red, to.red),
            yellow: l(self.yellow, to.yellow),
            media_pill: l(self.media_pill, to.media_pill),
            media_pill_hover: l(self.media_pill_hover, to.media_pill_hover),
            media_art_placeholder: l(self.media_art_placeholder, to.media_art_placeholder),
        }
    }

    // Roles, named as in Theme.qml.
    pub fn bg_widget(&self) -> Color32 {
        self.mantle
    }
    pub fn bg_popup(&self) -> Color32 {
        self.base
    }
    pub fn bg_hover(&self) -> Color32 {
        self.surface0
    }
    pub fn bg_hover_strong(&self) -> Color32 {
        self.surface1
    }
    pub fn bg_active(&self) -> Color32 {
        self.active_surface
    }
    pub fn separator(&self) -> Color32 {
        self.surface0
    }
    /// Outline of the pills: a mid surface tone with half of the accent.
    pub fn pill_border(&self) -> Color32 {
        tint(self.surface1, self.mauve, 0.5)
    }
    pub fn border_popup(&self) -> Color32 {
        self.pill_border()
    }
    pub fn media_pill_border_active(&self) -> Color32 {
        tint(self.surface1, self.mauve, 0.8)
    }
    pub fn text_primary(&self) -> Color32 {
        self.text
    }
    pub fn text_muted(&self) -> Color32 {
        self.subtext0
    }
    pub fn text_disabled(&self) -> Color32 {
        self.surface2
    }
    /// Text on accent-filled shapes.
    pub fn text_dark(&self) -> Color32 {
        self.on_accent
    }
    pub fn active_accent(&self) -> Color32 {
        self.mauve
    }
    pub fn active_accent_secondary(&self) -> Color32 {
        self.pink
    }
    pub fn button_confirm(&self) -> Color32 {
        self.rosewater
    }
}
