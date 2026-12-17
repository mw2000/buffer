//! Asks the Wayland compositor whether it can blur behind a window: one
//! registry round trip on a short-lived connection of our own, before GPUI
//! opens its connection.

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, QueueHandle};

/// The protocol `KWin` implements for blur behind a surface; GPUI uses it
/// for `WindowBackgroundAppearance::Blurred`.
const BLUR_MANAGER: &str = "org_kde_kwin_blur_manager";

/// The registry listener for the blur probe.
#[derive(Clone, Copy, Debug)]
pub struct WaylandBlur;

impl Dispatch<WlRegistry, GlobalListContents> for WaylandBlur {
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

impl WaylandBlur {
    /// Whether the session's Wayland compositor offers blur. False under X11
    /// or when the compositor cannot be reached.
    #[must_use]
    pub fn available() -> bool {
        let Ok(connection) = Connection::connect_to_env() else { return false };
        let Ok((globals, _queue)) = registry_queue_init::<Self>(&connection) else {
            return false;
        };
        globals.contents().with_list(|list| list.iter().any(|g| g.interface == BLUR_MANAGER))
    }
}
