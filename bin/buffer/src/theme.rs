//! Colours, fonts, and shapes, modelled on `NetNewsWire` 7's Liquid Glass
//! look in light and dark mode.
//!
//! The colours were sampled from `NetNewsWire` 7 screenshots on macOS 26. The
//! window follows the system appearance; `BUFFER_THEME=light|dark` overrides
//! it. The sidebar is glass: translucent over a compositor's blur, or a
//! frosted opaque tint when nothing blurs (see `backdrop`).

use gpui::{Hsla, Rgba, WindowAppearance, rgb, rgba};

use crate::backdrop::Backdrop;

/// Every colour the UI uses.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Theme {
    /// The window behind the floating sidebar.
    pub(crate) chrome: Hsla,
    /// The sidebar's glass.
    pub(crate) sidebar: Hsla,
    /// The hairline edge of glass surfaces.
    pub(crate) rim: Hsla,
    /// Timeline and article background.
    pub(crate) pane: Hsla,
    /// Capsules, menus, sheets, and the status toast. Opaque: nothing in
    /// the window can blur what is under them, and unblurred text showing
    /// through would hurt legibility.
    pub(crate) glass: Hsla,
    /// Soft shadows under floating glass.
    pub(crate) shadow: Hsla,
    /// The dimmed window behind a sheet.
    pub(crate) scrim: Hsla,
    /// Sidebar row text.
    pub(crate) sidebar_text: Hsla,
    /// Unread counts and section headers.
    pub(crate) sidebar_dim: Hsla,
    /// The selected sidebar row: a soft tint, not the accent.
    pub(crate) sidebar_selected: Hsla,
    /// Rows and buttons under the pointer.
    pub(crate) hover: Hsla,
    /// Buttons being pressed.
    pub(crate) pressed: Hsla,
    /// Secondary push buttons.
    pub(crate) control: Hsla,
    /// Timeline titles.
    pub(crate) title: Hsla,
    /// Summaries, feed names, dates.
    pub(crate) secondary: Hsla,
    /// The selected timeline row: solid accent with white text.
    pub(crate) selection: Hsla,
    pub(crate) on_selection: Hsla,
    pub(crate) on_selection_dim: Hsla,
    pub(crate) unread_dot: Hsla,
    /// Article title and body.
    pub(crate) article_title: Hsla,
    pub(crate) article_body: Hsla,
    pub(crate) article_feed: Hsla,
    pub(crate) dateline: Hsla,
    pub(crate) link: Hsla,
    /// Rules inside articles and the article header.
    pub(crate) rule: Hsla,
    /// The hairline between the timeline and the article.
    pub(crate) divider: Hsla,
    pub(crate) code_bg: Hsla,
    pub(crate) quote_bar: Hsla,
    pub(crate) danger: Hsla,
    /// Smart feed and folder icon colours.
    pub(crate) icon_today: Hsla,
    pub(crate) icon_star: Hsla,
    pub(crate) icon_folder: Hsla,
    /// Toolbar icons.
    pub(crate) icon: Hsla,
}

/// Corner radii and insets of the glass surfaces, in points.
pub(crate) mod shape {
    /// The floating sidebar's corners.
    pub(crate) const SIDEBAR_RADIUS: f32 = 18.0;
    /// The gap between the sidebar and the window's edges.
    pub(crate) const SIDEBAR_INSET: f32 = 8.0;
    /// Selected timeline rows and article code blocks.
    pub(crate) const ROW_RADIUS: f32 = 12.0;
    /// Selected sidebar rows and menu items.
    pub(crate) const ITEM_RADIUS: f32 = 8.0;
    /// Context menus.
    pub(crate) const MENU_RADIUS: f32 = 14.0;
    /// Sheets.
    pub(crate) const SHEET_RADIUS: f32 = 22.0;
    /// Text fields and lists inside sheets.
    pub(crate) const FIELD_RADIUS: f32 = 9.0;
}

fn color(value: Rgba) -> Hsla {
    value.into()
}

impl Theme {
    /// The theme for the window's appearance, unless `BUFFER_THEME` says
    /// otherwise, with glass suited to the backdrop.
    pub(crate) fn for_appearance(appearance: WindowAppearance, backdrop: Backdrop) -> Self {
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
            chrome: color(rgb(0x00F0_F0F0)),
            sidebar: color(rgb(0x00F8_F8F9)),
            rim: color(rgba(0x0000_0012)),
            pane: color(rgb(0x00FF_FFFF)),
            glass: color(rgb(0x00F9_F9F9)),
            shadow: color(rgba(0x0000_001F)),
            scrim: color(rgba(0x0000_001A)),
            sidebar_text: color(rgb(0x004A_4B4B)),
            sidebar_dim: color(rgb(0x0077_787A)),
            sidebar_selected: color(rgba(0x1E28_5013)),
            hover: color(rgba(0x0000_000B)),
            pressed: color(rgba(0x0000_0017)),
            control: color(rgba(0x0000_000F)),
            title: color(rgb(0x0026_2626)),
            secondary: color(rgb(0x0080_8080)),
            selection: color(rgb(0x0021_54CA)),
            on_selection: color(rgb(0x00FF_FFFF)),
            on_selection_dim: color(rgb(0x00D5_DFF5)),
            unread_dot: color(rgb(0x002E_6AE5)),
            article_title: color(rgb(0x0033_3333)),
            article_body: color(rgb(0x0000_0000)),
            article_feed: color(rgb(0x0033_3333)),
            dateline: color(rgb(0x007F_7F7F)),
            link: color(rgb(0x002D_69E6)),
            rule: color(rgb(0x00E8_E8E8)),
            divider: color(rgb(0x00E6_E6E6)),
            code_bg: color(rgb(0x00F2_F2F4)),
            quote_bar: color(rgb(0x00D0_D0D0)),
            danger: color(rgb(0x00D9_3A2B)),
            icon_today: color(rgb(0x00F0_8632)),
            icon_star: color(rgb(0x00F2_C853)),
            icon_folder: color(rgb(0x002C_69E6)),
            icon: color(rgb(0x0040_4040)),
        }
    }

    fn dark() -> Self {
        Self {
            chrome: color(rgb(0x001B_1B1B)),
            sidebar: color(rgb(0x0015_1516)),
            rim: color(rgba(0xFFFF_FF1A)),
            pane: color(rgb(0x001E_1E1E)),
            glass: color(rgb(0x002A_2A2B)),
            shadow: color(rgba(0x0000_0073)),
            scrim: color(rgba(0x0000_0040)),
            sidebar_text: color(rgb(0x00E7_E7E7)),
            sidebar_dim: color(rgb(0x0092_9294)),
            sidebar_selected: color(rgba(0xFFFF_FF14)),
            hover: color(rgba(0xFFFF_FF0D)),
            pressed: color(rgba(0xFFFF_FF1C)),
            control: color(rgba(0xFFFF_FF1F)),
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
            rule: color(rgb(0x0033_3333)),
            divider: color(rgb(0x0000_0000)),
            code_bg: color(rgb(0x002C_2C2E)),
            quote_bar: color(rgb(0x0050_5050)),
            danger: color(rgb(0x00FF_6B5E)),
            icon_today: color(rgb(0x00F0_8632)),
            icon_star: color(rgb(0x00F2_C853)),
            icon_folder: color(rgb(0x006C_9CEE)),
            icon: color(rgb(0x00D0_D0D0)),
        }
    }
}

/// The UI and reading font: the system sans, as `NetNewsWire` uses.
pub(crate) const SANS: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Noto Sans" };
/// Font for code.
pub(crate) const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "DejaVu Sans Mono" };
