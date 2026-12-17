//! The glass surfaces shared by the panes, sheets, and menus: capsules that
//! float over content, their soft shadows, and the fade under a floating
//! toolbar.
//!
//! Everything here is a plain quad or a two-stop gradient. Nothing samples
//! what is behind it, so no surface costs more to draw while the content
//! under it scrolls. Blurred shadows do cost frames, so only menus and
//! sheets, which are on screen briefly, have them.

use gpui::{BoxShadow, Div, Hsla, Styled, div, linear_color_stop, linear_gradient, point, px};

use crate::Theme;

/// Builds the glass surfaces.
#[derive(Clone, Copy, Debug)]
pub struct Glass;

/// How far a glass surface floats above the content.
#[derive(Clone, Copy, Debug)]
pub enum Elevation {
    /// Always on screen: the sidebar, toolbar capsules, the status toast.
    /// No shadow, only the rim: a blurred shadow is redrawn every frame,
    /// and measured with a software renderer it cost about 3 ms of every
    /// scrolling frame.
    Resting,
    /// Context menus and dragged feeds, on screen only briefly.
    Menu,
    /// Sheets.
    Sheet,
}

impl Glass {
    /// The soft shadow for `elevation`: a wide, faint ambient shadow, plus a
    /// tight one that defines the edge.
    fn shadow(theme: &Theme, elevation: Elevation) -> Vec<BoxShadow> {
        let (blur, offset) = match elevation {
            Elevation::Resting => return Vec::new(),
            Elevation::Menu => (28.0, 10.0),
            Elevation::Sheet => (48.0, 18.0),
        };
        vec![
            BoxShadow {
                color: theme.shadow,
                offset: point(px(0.0), px(offset)),
                blur_radius: px(blur),
                spread_radius: px(0.0),
            },
            BoxShadow {
                color: theme.shadow.opacity(0.5),
                offset: point(px(0.0), px(0.5)),
                blur_radius: px(1.5),
                spread_radius: px(0.0),
            },
        ]
    }

    /// A glass surface with a hairline rim, its corners rounded by the caller.
    #[must_use]
    pub fn surface(theme: &Theme, background: Hsla, elevation: Elevation) -> Div {
        let surface = div().bg(background).border_1().border_color(theme.rim);
        match elevation {
            Elevation::Resting => surface,
            Elevation::Menu | Elevation::Sheet => surface.shadow(Self::shadow(theme, elevation)),
        }
    }

    /// A glass capsule holding a group of toolbar buttons.
    #[must_use]
    pub fn capsule(theme: &Theme) -> Div {
        Self::surface(theme, theme.glass, Elevation::Resting)
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded_full()
    }

    /// The band behind a floating toolbar: the pane's colour fading out, so
    /// content scrolling underneath recedes instead of colliding with the
    /// toolbar's text.
    #[must_use]
    pub fn fade(theme: &Theme, height: f32) -> Div {
        div().absolute().top_0().left_0().right_0().h(px(height)).bg(linear_gradient(
            180.0,
            linear_color_stop(theme.pane, 0.7),
            linear_color_stop(theme.pane.opacity(0.0), 1.0),
        ))
    }
}
