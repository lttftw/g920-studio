//! G920 Studio palette and runtime dark/light theme.
//!
//! All UI colours are authored as the original dark-theme values (`c(0x...)`).
//! In light mode `c()` translates each token through [`light_hex`], so every
//! page switches consistently without threading a palette through each view.

use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{Hsla, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Dark => "深色",
            ThemeMode::Light => "浅色",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }

    pub fn from_str(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "dark" | "深色" => Some(ThemeMode::Dark),
            "light" | "浅色" => Some(ThemeMode::Light),
            _ => None,
        }
    }

    fn code(self) -> u8 {
        match self {
            ThemeMode::Dark => 0,
            ThemeMode::Light => 1,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(0);

pub fn mode() -> ThemeMode {
    if MODE.load(Ordering::Relaxed) == ThemeMode::Light.code() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

pub fn set_mode(next: ThemeMode) {
    MODE.store(next.code(), Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    mode() == ThemeMode::Dark
}

pub fn c(hex: u32) -> Hsla {
    if is_dark() {
        rgb(hex).into()
    } else {
        rgb(light_hex(hex)).into()
    }
}

/// Foreground for a solid accent fill (primary buttons, checked toggles).
pub fn on_accent() -> Hsla {
    if is_dark() {
        rgb(0x04141B).into()
    } else {
        rgb(0xFFFFFF).into()
    }
}

/// True-white / true-black helpers that must bypass the token translation.
pub fn pure_white() -> Hsla {
    rgb(0xFFFFFF).into()
}

/// Two-stop linear gradient background (`angle` in degrees, clockwise from up).
/// Endpoints are dark-theme tokens and are translated in light mode.
pub fn gradient(angle: f32, from: u32, to: u32) -> gpui::Background {
    gpui::linear_gradient(
        angle,
        gpui::linear_color_stop(c(from), 0.0),
        gpui::linear_color_stop(c(to), 1.0),
    )
}

// ---------------------------------------------------------------------------
// Dark palette (authoring values)
// ---------------------------------------------------------------------------

pub const BG: u32 = 0x070A0F;
pub const BG_SOFT: u32 = 0x090D14;
pub const SIDEBAR: u32 = 0x0B0F16;
pub const SIDEBAR_ACTIVE: u32 = 0x131C28;
pub const CARD: u32 = 0x101722;
pub const CARD_ALT: u32 = 0x0D131D;
pub const CARD_HOVER: u32 = 0x151F2D;
pub const BORDER: u32 = 0x1D2938;
pub const BORDER_STRONG: u32 = 0x293B50;
/// Softer, low-contrast hairline used for dividers and section rules.
pub const LINE: u32 = 0x182330;
pub const TEXT: u32 = 0xF1F5FA;
pub const TEXT_SOFT: u32 = 0xC7D2E1;
pub const MUTED: u32 = 0x95A3B8;
pub const DIM: u32 = 0x617086;
pub const CYAN: u32 = 0x65E6FF;
pub const CYAN_SOFT: u32 = 0x8CEBFF;
pub const VIOLET: u32 = 0x9887FF;
pub const LIME: u32 = 0xB8FF5A;
pub const GREEN: u32 = 0x45E6A2;
pub const AMBER: u32 = 0xFFC857;
pub const RED: u32 = 0xFF6B7A;
pub const BLUE: u32 = 0x6AA8FF;
// Extra accents for richer, more colourful surfaces.
pub const PINK: u32 = 0xFF7AC8;
pub const ORANGE: u32 = 0xFF9A4D;
pub const SKY: u32 = 0x5CC8FF;
pub const TEAL: u32 = 0x2DD4BF;

pub const ACCENT_BG: u32 = 0x0D2B37;
pub const ACCENT_BORDER: u32 = 0x1D6074;
pub const GREEN_BG: u32 = 0x0D2A22;
pub const GREEN_BORDER: u32 = 0x1D5A48;
pub const AMBER_BG: u32 = 0x2B2110;
pub const AMBER_BORDER: u32 = 0x675226;
pub const RED_BG: u32 = 0x2B131A;
pub const RED_BORDER: u32 = 0x6B303C;
pub const VIOLET_BG: u32 = 0x1B1832;
pub const VIOLET_BORDER: u32 = 0x403775;
pub const PINK_BG: u32 = 0x2B1830;
pub const PINK_BORDER: u32 = 0x6C3B62;
pub const ORANGE_BG: u32 = 0x2B1E10;
pub const ORANGE_BORDER: u32 = 0x6B4A26;
pub const BLUE_BG: u32 = 0x101F33;
pub const BLUE_BORDER: u32 = 0x2F5480;

/// A small palette used by the DPI LED colour picker.
pub const DPI_PALETTE: [[u8; 3]; 8] = [
    [255, 0, 0],
    [0, 0, 255],
    [0, 255, 0],
    [255, 255, 0],
    [0, 255, 255],
    [255, 0, 255],
    [255, 255, 255],
    [160, 80, 255],
];

/// Translate a dark-theme colour token into the light palette.
fn light_hex(hex: u32) -> u32 {
    match hex {
        // Surfaces / structure
        BG => 0xF2F5FA,
        BG_SOFT => 0xEEF2F8,
        SIDEBAR => 0xFFFFFF,
        SIDEBAR_ACTIVE => 0xE4F2F8,
        CARD => 0xFFFFFF,
        CARD_ALT => 0xF3F6FB,
        CARD_HOVER => 0xEAF2F8,
        BORDER => 0xDDE5EF,
        BORDER_STRONG => 0xB6C5D6,
        LINE => 0xE7EDF4,
        0x122433 => 0xE7F0F8,
        0x0F1723 => 0xFFFFFF,
        0x0F1A22 => 0xF3F7FC,
        0x101F2C => 0xEAF3FA,
        0x11182B => 0xE8ECF5,
        0x121B28 => 0xEEF4FA,
        0x141C28 => 0xEDF3F9,
        0x151E2B => 0xFFFFFF,
        0x16142B => 0xE6E3F6,
        0x161E2A => 0xEDF3F9,
        0x1A2534 => 0xEDF3F9,
        0x1D2A3B => 0xEEF4FA,
        0x1E190F => 0xFBF2E2,
        0x101722 => 0xFFFFFF,

        // Text hierarchy
        TEXT => 0x152235,
        TEXT_SOFT => 0x34475D,
        MUTED => 0x5C6C82,
        DIM => 0x64748B,

        // Accent foregrounds
        CYAN => 0x0B7285,
        CYAN_SOFT => 0x0C8DA4,
        VIOLET => 0x5B45CC,
        LIME => 0x4B7F12,
        GREEN => 0x0B8A62,
        AMBER => 0xA36600,
        RED => 0xC62F45,
        BLUE => 0x2366CC,
        PINK => 0xB82675,
        ORANGE => 0xB55B00,
        SKY => 0x0B7EA4,
        TEAL => 0x0C7C72,

        // Tinted containers
        ACCENT_BG => 0xE4F5FA,
        ACCENT_BORDER => 0x8AC9D5,
        GREEN_BG => 0xE2F5EE,
        GREEN_BORDER => 0x8FD3BA,
        AMBER_BG => 0xFBF0D9,
        AMBER_BORDER => 0xE4BE70,
        RED_BG => 0xFCE8EC,
        RED_BORDER => 0xEDB0B9,
        VIOLET_BG => 0xEEEBFC,
        VIOLET_BORDER => 0xC3B9EE,
        PINK_BG => 0xFBEBF5,
        PINK_BORDER => 0xEDB7D5,
        ORANGE_BG => 0xFDF2E4,
        ORANGE_BORDER => 0xEFC28F,
        BLUE_BG => 0xE8F1FD,
        BLUE_BORDER => 0xAEC9ED,

        // Raw authoring values used across pages
        0x122A38 => 0xE0F3FA,
        0xF0D9A4 => 0x6E4C00,
        0xFFC8C8 => 0x962537,
        0x1B3A48 => 0xAAD9E4,
        0xFFB6BE => 0xA11F32,
        0x1D5062 => 0x89C8D4,
        0x0E2B38 => 0xE4F5FA,
        0x04141B => 0x0B2530,
        0x2B3D53 => 0xC7D5E4,
        0x3A1821 => 0xF8D8DD,
        0x0A1018 => 0xF7FAFE,
        0x0A101E => 0xF6FAFE,
        0xFFA5AE => 0xB32438,
        0x06141B => 0x0B2530,
        0x0E2A36 => 0xE5F5FA,
        0x1D4B5C => 0x8CC4D2,
        0x123949 => 0xDCF1F7,
        0x22354A => 0xC3D3E2,
        0x0B1119 => 0xF7FAFD,
        0x2A3748 => 0xCDD8E5,
        0x9AF0FF => 0x0C8CA5,
        0x2A3658 => 0xD6DBF2,
        0xFFD0D5 => 0x86202F,
        0x2B5A6D => 0x8AC2CF,
        0x252346 => 0xD6D1F0,
        0x244B5C => 0xBEDDE6,
        0x0E151F => 0xF3F7FB,
        0x8A99AC => 0x8492A7,
        0x234052 => 0xC5DCE5,
        0x06171F => 0x0B2530,
        0x233646 => 0xC7D8E5,
        0x494080 => 0xA89ED8,
        0x0D2B39 => 0xE2F5FB,
        0x080D15 => 0xF3F7FC,
        0x5BDBFF => 0x4CC3E6,
        0x6E70FF => 0x7880F2,
        0x1C1837 => 0xEEEAFB,
        0x0B101E => 0xFBFAFF,
        0x312A67 => 0xE5DFF8,
        0x11192C => 0xF3F5FB,
        0x1A4657 => 0xDDF2F7,
        0x16233D => 0xEAF0FB,

        // Sensible fallback for future one-off colours: light surfaces/text
        // become dark equivalents, saturated accents are kept (slightly dark).
        _ => fallback_light(hex),
    }
}

fn fallback_light(hex: u32) -> u32 {
    let r = ((hex >> 16) & 0xFF) as f32;
    let g = ((hex >> 8) & 0xFF) as f32;
    let b = (hex & 0xFF) as f32;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let sat = if max <= 0.0 { 0.0 } else { (max - min) / max };
    if sat > 0.45 && max > 0.45 {
        // Saturated accent: darken enough for white backgrounds.
        let scale = 0.72;
        let clamp = |v: f32| (v * scale).clamp(0.0, 255.0) as u32;
        return (clamp(r) << 16) | (clamp(g) << 8) | clamp(b);
    }
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if lum < 80.0 {
        0xF2F6FB
    } else if lum > 180.0 {
        0x18263A
    } else {
        hex
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_palette_has_readable_contrast() {
        // Surface/text pairs that matter most in light mode.
        let pairs = [
            (BG, 0xF2F5FA, TEXT, 0x152235),
            (CARD, 0xFFFFFF, TEXT_SOFT, 0x34475D),
            (CARD_ALT, 0xF3F6FB, MUTED, 0x5C6C82),
            (ACCENT_BG, 0xE4F5FA, CYAN, 0x0B7285),
        ];
        for (dark, expected_surface, ink, expected_ink) in pairs {
            assert_eq!(light_hex(dark), expected_surface);
            assert_eq!(light_hex(ink), expected_ink);
        }
    }

    #[test]
    fn theme_round_trips_through_mode_strings() {
        assert_eq!(ThemeMode::from_str("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::from_str("DARK"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::Light.next(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
    }
}
