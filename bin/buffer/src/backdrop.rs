//! What sits behind the sidebar's glass: the desktop, blurred by the
//! compositor, or a frosted colour drawn by Buffer itself.
//!
//! A translucent window is only readable when the compositor blurs what is
//! behind it. macOS always does. On Linux, KDE's `KWin` advertises the
//! `org_kde_kwin_blur_manager` Wayland global and Hyprland blurs every
//! translucent window; GNOME, Sway, and X11 do neither, so there the window
//! stays opaque and the glass is a tinted colour. `BUFFER_BLUR=on|off`
//! overrides the detection.

use gpui::{Global, WindowBackgroundAppearance};

/// The window's backdrop; a GPUI global, detected once at launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The compositor blurs the desktop behind translucent surfaces.
    Blurred,
    /// Nothing blurs; every surface is opaque.
    Opaque,
}

impl Global for Backdrop {}

impl Backdrop {
    /// Detects the backdrop of the desktop the app runs on.
    pub fn detect() -> Self {
        match std::env::var("BUFFER_BLUR").as_deref() {
            Ok("on" | "1") => return Self::Blurred,
            Ok("off" | "0") => return Self::Opaque,
            _ => {}
        }
        if cfg!(target_os = "macos") || compositor_blurs() { Self::Blurred } else { Self::Opaque }
    }

    /// The window background to request from the platform.
    pub fn window_background(self) -> WindowBackgroundAppearance {
        match self {
            Self::Blurred => WindowBackgroundAppearance::Blurred,
            Self::Opaque => WindowBackgroundAppearance::Opaque,
        }
    }
}

#[cfg(target_os = "linux")]
fn compositor_blurs() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() || wayland::has_blur_manager()
}

#[cfg(not(target_os = "linux"))]
fn compositor_blurs() -> bool {
    false
}

#[cfg(target_os = "linux")]
mod wayland {
    //! One registry round trip on a short-lived connection of our own; GPUI
    //! opens its connection afterwards.

    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Connection, Dispatch, QueueHandle};

    /// The protocol `KWin` implements for blur behind a surface; GPUI uses it
    /// for `WindowBackgroundAppearance::Blurred`.
    const BLUR_MANAGER: &str = "org_kde_kwin_blur_manager";

    struct Registry;

    impl Dispatch<WlRegistry, GlobalListContents> for Registry {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    /// Whether the session's Wayland compositor offers blur. False under X11
    /// or when the compositor cannot be reached.
    pub(super) fn has_blur_manager() -> bool {
        let Ok(connection) = Connection::connect_to_env() else { return false };
        let Ok((globals, _queue)) = registry_queue_init::<Registry>(&connection) else {
            return false;
        };
        globals.contents().with_list(|list| list.iter().any(|g| g.interface == BLUR_MANAGER))
    }
}
