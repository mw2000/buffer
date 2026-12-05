//! Colours and fonts. The palette is the warm paper-and-ink one from the
//! original Svelte app, in light and dark variants that follow the system.

use gpui::{Hsla, Rgba, WindowAppearance, rgb, rgba};

/// Every colour the UI uses.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg_app: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_panel: Hsla,
    pub bg_hover: Hsla,
    pub bg_active: Hsla,
    pub bg_elevated: Hsla,
    pub text_1: Hsla,
    pub text_2: Hsla,
    pub text_3: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub danger: Hsla,
    pub code_bg: Hsla,
}

fn color(value: Rgba) -> Hsla {
    value.into()
}

impl Theme {
    /// The theme for the window's current appearance.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    fn light() -> Self {
        Self {
            bg_app: color(rgb(0x00FA_F8F5)),
            bg_sidebar: color(rgb(0x00F0_EDE8)),
            bg_panel: color(rgb(0x00FF_FFFF)),
            bg_hover: color(rgba(0x1C19_170A)),
            bg_active: color(rgba(0x1C19_1712)),
            bg_elevated: color(rgb(0x00FF_FFFF)),
            text_1: color(rgb(0x001C_1917)),
            text_2: color(rgb(0x0057_534E)),
            text_3: color(rgb(0x00A8_A29E)),
            border: color(rgb(0x00E7_E5E4)),
            border_subtle: color(rgb(0x00F0_EEEC)),
            accent: color(rgb(0x00C2_410C)),
            accent_soft: color(rgba(0xC241_0C16)),
            danger: color(rgb(0x00DC_2626)),
            code_bg: color(rgba(0x1C19_170D)),
        }
    }

    fn dark() -> Self {
        Self {
            bg_app: color(rgb(0x001A_1816)),
            bg_sidebar: color(rgb(0x0014_1210)),
            bg_panel: color(rgb(0x001E_1C19)),
            bg_hover: color(rgba(0xFFFF_FF0D)),
            bg_active: color(rgba(0xFFFF_FF16)),
            bg_elevated: color(rgb(0x0024_2220)),
            text_1: color(rgb(0x00F5_F0EB)),
            text_2: color(rgb(0x00A8_A29E)),
            text_3: color(rgb(0x0078_716C)),
            border: color(rgb(0x002C_2825)),
            border_subtle: color(rgb(0x0026_2320)),
            accent: color(rgb(0x00EA_580C)),
            accent_soft: color(rgba(0xEA58_0C1F)),
            danger: color(rgb(0x00EF_4444)),
            code_bg: color(rgba(0xFFFF_FF12)),
        }
    }
}

/// Font for reading.
pub const SERIF: &str = if cfg!(target_os = "macos") { "Georgia" } else { "Noto Serif" };
/// Font for chrome: lists, labels, buttons.
pub const SANS: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Noto Sans" };
/// Font for code.
pub const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "DejaVu Sans Mono" };
