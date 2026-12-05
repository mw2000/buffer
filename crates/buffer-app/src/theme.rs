//! Colours and fonts, modelled on `NetNewsWire`'s light and dark appearances.
//!
//! The values were sampled from `NetNewsWire` 7 screenshots. The window
//! follows the system appearance; `BUFFER_THEME=light|dark` overrides it.

use gpui::{Hsla, Rgba, WindowAppearance, rgb};

/// Every colour the UI uses.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Sidebar background.
    pub sidebar: Hsla,
    /// Timeline and article background.
    pub pane: Hsla,
    /// Toolbar, menus, the add-source sheet.
    pub elevated: Hsla,
    /// Sidebar row text.
    pub sidebar_text: Hsla,
    /// Unread counts and section headers.
    pub sidebar_dim: Hsla,
    /// The selected sidebar row's background.
    pub sidebar_selected: Hsla,
    pub hover: Hsla,
    /// Timeline titles.
    pub title: Hsla,
    /// Summaries, feed names, dates.
    pub secondary: Hsla,
    /// The selected timeline row: solid accent with white text.
    pub selection: Hsla,
    pub on_selection: Hsla,
    pub on_selection_dim: Hsla,
    pub unread_dot: Hsla,
    /// Article title and body.
    pub article_title: Hsla,
    pub article_body: Hsla,
    pub article_feed: Hsla,
    pub dateline: Hsla,
    pub link: Hsla,
    pub rule: Hsla,
    pub code_bg: Hsla,
    pub quote_bar: Hsla,
    pub danger: Hsla,
    /// Smart feed and folder icon colours.
    pub icon_today: Hsla,
    pub icon_star: Hsla,
    pub icon_folder: Hsla,
    /// Toolbar icons.
    pub icon: Hsla,
}

fn color(value: Rgba) -> Hsla {
    value.into()
}

impl Theme {
    /// The theme for the window's appearance, unless `BUFFER_THEME` says otherwise.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match std::env::var("BUFFER_THEME").as_deref() {
            Ok("dark") => return Self::dark(),
            Ok("light") => return Self::light(),
            _ => {}
        }
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    fn light() -> Self {
        Self {
            sidebar: color(rgb(0x00F8_F7F7)),
            pane: color(rgb(0x00FF_FFFF)),
            elevated: color(rgb(0x00FF_FFFF)),
            sidebar_text: color(rgb(0x004A_4B4B)),
            sidebar_dim: color(rgb(0x0077_787A)),
            sidebar_selected: color(rgb(0x00E3_E5EC)),
            hover: color(rgb(0x00EF_EFF1)),
            title: color(rgb(0x0026_2626)),
            secondary: color(rgb(0x0080_8080)),
            selection: color(rgb(0x0021_54C9)),
            on_selection: color(rgb(0x00FF_FFFF)),
            on_selection_dim: color(rgb(0x00D5_DFF5)),
            unread_dot: color(rgb(0x002E_6AE5)),
            article_title: color(rgb(0x0033_3333)),
            article_body: color(rgb(0x0000_0000)),
            article_feed: color(rgb(0x0033_3333)),
            dateline: color(rgb(0x007F_7F7F)),
            link: color(rgb(0x002D_69E6)),
            rule: color(rgb(0x00E5_E5E5)),
            code_bg: color(rgb(0x00EE_EEEE)),
            quote_bar: color(rgb(0x00D0_D0D0)),
            danger: color(rgb(0x00D9_3A2B)),
            icon_today: color(rgb(0x00F0_8632)),
            icon_star: color(rgb(0x00F2_C853)),
            icon_folder: color(rgb(0x002C_69E6)),
            icon: color(rgb(0x0055_5555)),
        }
    }

    fn dark() -> Self {
        Self {
            sidebar: color(rgb(0x0016_1515)),
            pane: color(rgb(0x001E_1E1E)),
            elevated: color(rgb(0x0028_2828)),
            sidebar_text: color(rgb(0x00E7_E7E7)),
            sidebar_dim: color(rgb(0x0092_9294)),
            sidebar_selected: color(rgb(0x002E_2F33)),
            hover: color(rgb(0x0026_2626)),
            title: color(rgb(0x00DD_DDDD)),
            secondary: color(rgb(0x009A_9A9A)),
            selection: color(rgb(0x004E_78C1)),
            on_selection: color(rgb(0x00FF_FFFF)),
            on_selection_dim: color(rgb(0x00DC_E5F5)),
            unread_dot: color(rgb(0x006B_9AE9)),
            article_title: color(rgb(0x00E0_E0E0)),
            article_body: color(rgb(0x00F2_F2F2)),
            article_feed: color(rgb(0x006D_9DED)),
            dateline: color(rgb(0x008F_8F8F)),
            link: color(rgb(0x006C_9CED)),
            rule: color(rgb(0x0035_3535)),
            code_bg: color(rgb(0x0033_3333)),
            quote_bar: color(rgb(0x0050_5050)),
            danger: color(rgb(0x00FF_6B5E)),
            icon_today: color(rgb(0x00F0_8632)),
            icon_star: color(rgb(0x00F2_C853)),
            icon_folder: color(rgb(0x006C_9CEE)),
            icon: color(rgb(0x00B8_B8B8)),
        }
    }
}

/// The UI and reading font: the system sans, as `NetNewsWire` uses.
pub const SANS: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Noto Sans" };
/// Font for code.
pub const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "DejaVu Sans Mono" };
