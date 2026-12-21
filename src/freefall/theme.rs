//! Freefall's design tokens (app/Sources/FreefallApp/Theme.swift), light and dark.

use super::gfx::{Font, Rgba};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub canopy: Rgba,
    pub canopy_hi: Rgba,
    pub canopy_deep: Rgba,
    pub canopy_soft: Rgba,
    pub sky: Rgba,
    pub hold: Rgba,
    pub hold_deep: Rgba,
    pub cutaway: Rgba,
    pub landed: Rgba,
    pub ink: Rgba,
    pub ink2: Rgba,
    pub ink3: Rgba,
    pub hairline: Rgba,
    pub hairline_strong: Rgba,
    pub surface: Rgba,
    pub surface_sunken: Rgba,
    /// The popover / floating material: tint over a blurred backdrop. Windows has
    /// no backdrop behind layered windows here, so the tint is used opaque-ish.
    pub material: Rgba,
    /// Window background of titled windows (NSWindow windowBackgroundColor).
    pub window_bg: Rgba,
    /// Grouped form section background (Settings).
    pub group_bg: Rgba,
    /// Sidebar background (NavigationSplitView source list).
    pub sidebar_bg: Rgba,
    pub sidebar_sel: Rgba,
}

impl Theme {
    pub fn new(dark: bool) -> Theme {
        if dark {
            Theme {
                dark,
                canopy: Rgba::hex(0xFF7246),
                canopy_hi: Rgba::hex(0xFF9C73),
                canopy_deep: Rgba::hex(0xF0582B),
                canopy_soft: Rgba::hexa(0xFF7246, 0.16),
                sky: Rgba::hex(0x7EAFFF),
                hold: Rgba::hex(0xFFBB2E),
                hold_deep: Rgba::hex(0xE8A010),
                cutaway: Rgba::hex(0xFF5577),
                landed: Rgba::hex(0x38C98B),
                ink: Rgba::hex(0xF3F4F7),
                ink2: Rgba::hex(0xA4A9B5),
                ink3: Rgba::hex(0x6D7380),
                hairline: Rgba::hexa(0xFFFFFF, 0.09),
                hairline_strong: Rgba::hexa(0xFFFFFF, 0.16),
                surface: Rgba::hex(0x1D1F26),
                surface_sunken: Rgba::hex(0x15171C),
                material: Rgba::hexa(0x1E2028, 0.97),
                window_bg: Rgba::hex(0x1E1E1E),
                group_bg: Rgba::hexa(0xFFFFFF, 0.05),
                sidebar_bg: Rgba::hex(0x262626),
                sidebar_sel: Rgba::hexa(0xFFFFFF, 0.10),
            }
        } else {
            Theme {
                dark,
                canopy: Rgba::hex(0xFF6233),
                canopy_hi: Rgba::hex(0xFF8F61),
                canopy_deep: Rgba::hex(0xE34A1C),
                canopy_soft: Rgba::hexa(0xFF6233, 0.12),
                sky: Rgba::hex(0x5E9BFF),
                hold: Rgba::hex(0xF2A600),
                hold_deep: Rgba::hex(0xD48A00),
                cutaway: Rgba::hex(0xE3365A),
                landed: Rgba::hex(0x1FA971),
                ink: Rgba::hex(0x15171C),
                ink2: Rgba::hex(0x5A606C),
                ink3: Rgba::hex(0x8C919C),
                hairline: Rgba::hexa(0x15171C, 0.10),
                hairline_strong: Rgba::hexa(0x15171C, 0.16),
                surface: Rgba::hex(0xFFFFFF),
                surface_sunken: Rgba::hex(0xF2F3F5),
                material: Rgba::hexa(0xFBFBFC, 0.985),
                window_bg: Rgba::hex(0xECECEC),
                group_bg: Rgba::hexa(0x000000, 0.035),
                sidebar_bg: Rgba::hex(0xE4E4E6),
                sidebar_sel: Rgba::hexa(0x000000, 0.08),
            }
        }
    }

    /// The buddy's body gradient stops for a state.
    pub fn body(&self, state: super::state::BuddyState) -> [Rgba; 3] {
        use super::state::BuddyState::*;
        match state {
            Paused | Waiting => [self.hold.a(0.85), self.hold, self.hold_deep],
            Error => [self.cutaway.a(0.85), self.cutaway, self.cutaway.mix(Rgba::BLACK, 0.12)],
            _ => [self.canopy_hi, self.canopy, self.canopy_deep],
        }
    }
}

/// Windows "Apps use light theme" = 0 means dark.
pub fn system_dark() -> bool {
    if let Ok(v) = std::env::var("MACHDOCK_FREEFALL_THEME") {
        return v == "dark";
    }
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    key.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(false)
}

// Typography (Theme.swift `Font` tokens). SF Pro sizes map 1:1 to Segoe UI Variable.
pub const TITLE: Font = Font::sans(15.0, 600);
pub const HEADLINE: Font = Font::sans(13.0, 600);
pub const BODY: Font = Font::sans(13.0, 400);
pub const BUBBLE: Font = Font::sans(13.5, 500);
pub const LABEL: Font = Font::sans(12.0, 600);
pub const CALLOUT: Font = Font::sans(12.0, 400);
pub const CAPTION: Font = Font::sans(11.0, 500);
pub const MONO: Font = Font::mono(11.0, 400);
pub const MONO_STRONG: Font = Font::mono(11.0, 600);

// Radii.
pub const R_BUBBLE: f32 = 14.0;
pub const R_POPOVER: f32 = 14.0;
pub const R_CARD: f32 = 10.0;
pub const R_FIELD: f32 = 8.0;
pub const POPOVER_PAD: f32 = 14.0;

// Segoe Fluent Icons stand-ins for the SF Symbols the Swift app uses (a full
// table, so not every glyph is in use).
#[allow(dead_code)]
pub mod icon {
    pub const GEAR: char = '\u{E713}';
    pub const MIC: char = '\u{E720}';
    pub const MIC_FILL: char = '\u{F12E}';
    pub const CHECK: char = '\u{E73E}';
    pub const XMARK: char = '\u{E711}';
    pub const WARNING: char = '\u{E7BA}';
    pub const COPY: char = '\u{E8C8}';
    pub const REFRESH: char = '\u{E72C}';
    pub const HISTORY: char = '\u{E81C}';
    pub const LOCK: char = '\u{E72E}';
    pub const SHIELD: char = '\u{EA18}';
    pub const INFO: char = '\u{E946}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const CPU: char = '\u{E950}';
    pub const SEARCH: char = '\u{E721}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_UP: char = '\u{E70E}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const CHEVRON_LEFT: char = '\u{E76B}';
    pub const PLAY: char = '\u{E768}';
    pub const SPEAKER: char = '\u{E767}';
    pub const NOTE: char = '\u{E70B}';
    pub const EYE: char = '\u{E7B3}';
    pub const SPARKLE: char = '\u{E945}';
    pub const POINTER: char = '\u{E8B0}';
    pub const CLOCK: char = '\u{E823}';
    pub const UPDOWN: char = '\u{E8CB}';
    pub const KEY: char = '\u{E8D7}';
    pub const PERSON: char = '\u{E77B}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const BOLT: char = '\u{E945}';
    pub const EXT: char = '\u{E8A7}';
}
