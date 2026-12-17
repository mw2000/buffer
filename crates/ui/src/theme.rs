//! Colours, fonts, and shapes, modelled on `NetNewsWire` 7's Liquid Glass
//! look in light and dark mode.
//!
//! The colours were sampled from `NetNewsWire` 7 screenshots on macOS 26. The
//! window follows the system appearance; `BUFFER_THEME=light|dark` overrides
//! it. The sidebar is glass: translucent over a compositor's blur, or a
//! frosted opaque tint when nothing blurs (see `backdrop`).

use gpui::{Hsla, Rgba, WindowAppearance, rgb, rgba};

use crate::Backdrop;

/// Every colour the UI uses.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// The window behind the floating sidebar.
    pub chrome: Hsla,
    /// The sidebar's glass.
    pub sidebar: Hsla,
    /// The hairline edge of glass surfaces.
    pub rim: Hsla,
    /// Timeline and article background.
    pub pane: Hsla,
    /// Capsules, menus, sheets, and the status toast. Opaque: nothing in
    /// the window can blur what is under them, and unblurred text showing
    /// through would hurt legibility.
    pub glass: Hsla,
    /// Soft shadows under floating glass.
    pub shadow: Hsla,
    /// The dimmed window behind a sheet.
    pub scrim: Hsla,
    /// Sidebar row text.
    pub sidebar_text: Hsla,
    /// Unread counts and section headers.
    pub sidebar_dim: Hsla,
    /// The selected sidebar row: a soft tint, not the accent.
    pub sidebar_selected: Hsla,
    /// Rows and buttons under the pointer.
    pub hover: Hsla,
    /// Buttons being pressed.
    pub pressed: Hsla,
    /// Secondary push buttons.
    pub control: Hsla,
    /// Timeline titles.
    pub title: Hsla,
    /// Summaries, feed names, dates.
    pub secondary: Hsla,
    /// The selected timeline row: solid accent with white text.
    pub selection: Hsla,
    /// Text on the selection.
    pub on_selection: Hsla,
    /// Secondary text on the selection.
    pub on_selection_dim: Hsla,
    /// The dot beside unread entries.
    pub unread_dot: Hsla,
    /// Article title and body.
    pub article_title: Hsla,
    /// Article body text.
    pub article_body: Hsla,
    /// The feed name above an article.
    pub article_feed: Hsla,
    /// The date under an article's title.
    pub dateline: Hsla,
    /// Links in articles.
    pub link: Hsla,
    /// Rules inside articles and the article header.
    pub rule: Hsla,
    /// The hairline between the timeline and the article.
    pub divider: Hsla,
    /// Behind code blocks.
    pub code_bg: Hsla,
    /// The bar beside block quotes.
    pub quote_bar: Hsla,
    /// Errors and destructive buttons.
    pub danger: Hsla,
    /// Smart feed and folder icon colours.
    pub icon_today: Hsla,
    /// The Starred icon.
    pub icon_star: Hsla,
    /// Folder icons.
    pub icon_folder: Hsla,
    /// Toolbar icons.
    pub icon: Hsla,
}

/// Corner radii and insets of the glass surfaces, in points.
#[derive(Clone, Copy, Debug)]
pub struct Shape;

impl Shape {
    /// The floating sidebar's corners.
    pub const SIDEBAR_RADIUS: f32 = 18.0;
    /// The gap between the sidebar and the window's edges.
    pub const SIDEBAR_INSET: f32 = 8.0;
    /// Selected timeline rows and article code blocks.
    pub const ROW_RADIUS: f32 = 12.0;
    /// Selected sidebar rows and menu items.
    pub const ITEM_RADIUS: f32 = 8.0;
    /// Context menus.
    pub const MENU_RADIUS: f32 = 14.0;
    /// Sheets.
    pub const SHEET_RADIUS: f32 = 22.0;
    /// Text fields and lists inside sheets.
    pub const FIELD_RADIUS: f32 = 9.0;
}

impl Theme {
    /// The theme for the window's appearance, unless `BUFFER_THEME` says
    /// otherwise, with glass suited to the backdrop.
    #[must_use]
    pub fn for_appearance(appearance: WindowAppearance, backdrop: Backdrop) -> Self {
        let dark = match std::env::var("BUFFER_THEME").as_deref() {
            Ok("dark") => true,
            Ok("light") => false,
            _ => matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        let mut theme = if dark { Self::dark() } else { Self::light() };
        if backdrop == Backdrop::Blurred {
            // Translucent enough to show the blurred desktop, opaque enough
            // to keep the sidebar's text above 4.5:1 over any wallpaper.
            theme.sidebar = theme.sidebar.opacity(0.74);
            theme.chrome = theme.chrome.opacity(0.55);
        }
        theme
    }

    fn light() -> Self {
        Self {
            chrome: Self::color(rgb(0x00F0_F0F0)),
            sidebar: Self::color(rgb(0x00F8_F8F9)),
            rim: Self::color(rgba(0x0000_0012)),
            pane: Self::color(rgb(0x00FF_FFFF)),
            glass: Self::color(rgb(0x00F9_F9F9)),
            shadow: Self::color(rgba(0x0000_001F)),
            scrim: Self::color(rgba(0x0000_001A)),
            sidebar_text: Self::color(rgb(0x004A_4B4B)),
            sidebar_dim: Self::color(rgb(0x0077_787A)),
            sidebar_selected: Self::color(rgba(0x1E28_5013)),
            hover: Self::color(rgba(0x0000_000B)),
            pressed: Self::color(rgba(0x0000_0017)),
            control: Self::color(rgba(0x0000_000F)),
            title: Self::color(rgb(0x0026_2626)),
            secondary: Self::color(rgb(0x0080_8080)),
            selection: Self::color(rgb(0x0021_54CA)),
            on_selection: Self::color(rgb(0x00FF_FFFF)),
            on_selection_dim: Self::color(rgb(0x00D5_DFF5)),
            unread_dot: Self::color(rgb(0x002E_6AE5)),
            article_title: Self::color(rgb(0x0033_3333)),
            article_body: Self::color(rgb(0x0000_0000)),
            article_feed: Self::color(rgb(0x0033_3333)),
            dateline: Self::color(rgb(0x007F_7F7F)),
            link: Self::color(rgb(0x002D_69E6)),
            rule: Self::color(rgb(0x00E8_E8E8)),
            divider: Self::color(rgb(0x00E6_E6E6)),
            code_bg: Self::color(rgb(0x00F2_F2F4)),
            quote_bar: Self::color(rgb(0x00D0_D0D0)),
            danger: Self::color(rgb(0x00D9_3A2B)),
            icon_today: Self::color(rgb(0x00F0_8632)),
            icon_star: Self::color(rgb(0x00F2_C853)),
            icon_folder: Self::color(rgb(0x002C_69E6)),
            icon: Self::color(rgb(0x0040_4040)),
        }
    }

    fn dark() -> Self {
        Self {
            chrome: Self::color(rgb(0x001B_1B1B)),
            sidebar: Self::color(rgb(0x0015_1516)),
            rim: Self::color(rgba(0xFFFF_FF1A)),
            pane: Self::color(rgb(0x001E_1E1E)),
            glass: Self::color(rgb(0x002A_2A2B)),
            shadow: Self::color(rgba(0x0000_0073)),
            scrim: Self::color(rgba(0x0000_0040)),
            sidebar_text: Self::color(rgb(0x00E7_E7E7)),
            sidebar_dim: Self::color(rgb(0x0092_9294)),
            sidebar_selected: Self::color(rgba(0xFFFF_FF14)),
            hover: Self::color(rgba(0xFFFF_FF0D)),
            pressed: Self::color(rgba(0xFFFF_FF1C)),
            control: Self::color(rgba(0xFFFF_FF1F)),
            title: Self::color(rgb(0x00DD_DDDD)),
            secondary: Self::color(rgb(0x009A_9A9A)),
            selection: Self::color(rgb(0x004E_78C1)),
            on_selection: Self::color(rgb(0x00FF_FFFF)),
            on_selection_dim: Self::color(rgb(0x00DC_E5F5)),
            unread_dot: Self::color(rgb(0x006B_9AE9)),
            article_title: Self::color(rgb(0x00E0_E0E0)),
            article_body: Self::color(rgb(0x00F2_F2F2)),
            article_feed: Self::color(rgb(0x006D_9DED)),
            dateline: Self::color(rgb(0x008F_8F8F)),
            link: Self::color(rgb(0x006C_9CED)),
            rule: Self::color(rgb(0x0033_3333)),
            divider: Self::color(rgb(0x0000_0000)),
            code_bg: Self::color(rgb(0x002C_2C2E)),
            quote_bar: Self::color(rgb(0x0050_5050)),
            danger: Self::color(rgb(0x00FF_6B5E)),
            icon_today: Self::color(rgb(0x00F0_8632)),
            icon_star: Self::color(rgb(0x00F2_C853)),
            icon_folder: Self::color(rgb(0x006C_9CEE)),
            icon: Self::color(rgb(0x00D0_D0D0)),
        }
    }
}

/// The UI and reading font: the system sans, as `NetNewsWire` uses.
pub const SANS: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Noto Sans" };
/// Font for code.
pub const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "DejaVu Sans Mono" };

impl Theme {
    fn color(value: Rgba) -> Hsla {
        value.into()
    }
}
