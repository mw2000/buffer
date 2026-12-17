//! What sits behind the sidebar's glass: the desktop, blurred by the
//! compositor, or a frosted colour drawn by Buffer itself.
//!
//! A translucent window is only readable when the compositor blurs what is
//! behind it. macOS always does. On Linux, KDE's `KWin` advertises the
//! `org_kde_kwin_blur_manager` Wayland global and Hyprland blurs every
//! translucent window; GNOME, Sway, and X11 do neither, so there the window
//! stays opaque and the glass is a tinted colour. `BUFFER_BLUR=on|off`
//! overrides the detection.

use gpui::WindowBackgroundAppearance;

#[cfg(target_os = "linux")]
use crate::WaylandBlur;

/// The window's backdrop, detected once at launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The compositor blurs the desktop behind translucent surfaces.
    Blurred,
    /// Nothing blurs; every surface is opaque.
    Opaque,
}

impl Backdrop {
    /// Detects the backdrop of the desktop the app runs on.
    #[must_use]
    pub fn detect() -> Self {
        match std::env::var("BUFFER_BLUR").as_deref() {
            Ok("on" | "1") => return Self::Blurred,
            Ok("off" | "0") => return Self::Opaque,
            _ => {}
        }
        if cfg!(target_os = "macos") || Self::compositor_blurs() {
            Self::Blurred
        } else {
            Self::Opaque
        }
    }

    /// The window background to request from the platform.
    #[must_use]
    pub fn window_background(self) -> WindowBackgroundAppearance {
        match self {
            Self::Blurred => WindowBackgroundAppearance::Blurred,
            Self::Opaque => WindowBackgroundAppearance::Opaque,
        }
    }
}

impl Backdrop {
    #[cfg(target_os = "linux")]
    fn compositor_blurs() -> bool {
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() || WaylandBlur::available()
    }

    #[cfg(not(target_os = "linux"))]
    fn compositor_blurs() -> bool {
        false
    }
}
