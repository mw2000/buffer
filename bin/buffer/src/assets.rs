//! Icons compiled into the binary, served to GPUI's `svg()`.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

/// Every icon, by the path views ask for.
const ICONS: &[(&str, &[u8])] = &[
    ("icons/all-unread.svg", include_bytes!("../assets/icons/all-unread.svg")),
    ("icons/chevron-down.svg", include_bytes!("../assets/icons/chevron-down.svg")),
    ("icons/chevron-right.svg", include_bytes!("../assets/icons/chevron-right.svg")),
    ("icons/circle-fill.svg", include_bytes!("../assets/icons/circle-fill.svg")),
    ("icons/circle.svg", include_bytes!("../assets/icons/circle.svg")),
    ("icons/comments.svg", include_bytes!("../assets/icons/comments.svg")),
    ("icons/compass.svg", include_bytes!("../assets/icons/compass.svg")),
    ("icons/folder.svg", include_bytes!("../assets/icons/folder.svg")),
    ("icons/mark-all-read.svg", include_bytes!("../assets/icons/mark-all-read.svg")),
    ("icons/next-unread.svg", include_bytes!("../assets/icons/next-unread.svg")),
    ("icons/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("icons/refresh.svg", include_bytes!("../assets/icons/refresh.svg")),
    ("icons/star-fill.svg", include_bytes!("../assets/icons/star-fill.svg")),
    ("icons/star.svg", include_bytes!("../assets/icons/star.svg")),
    ("icons/sun.svg", include_bytes!("../assets/icons/sun.svg")),
];

/// The app's [`AssetSource`].
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let icon = ICONS.iter().find(|(name, _)| *name == path);
        Ok(icon.map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let names = ICONS.iter().map(|(name, _)| *name).filter(|name| name.starts_with(path));
        Ok(names.map(SharedString::from).collect())
    }
}
