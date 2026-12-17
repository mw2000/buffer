#![doc = include_str!("../README.md")]

mod assets;
pub use assets::Assets;

mod backdrop;
pub use backdrop::Backdrop;

mod frames;
pub use frames::Frames;

mod glass;
pub use glass::{Elevation, Glass};

mod launcher;
pub use launcher::Launcher;

mod menus;
pub use menus::{Menu, MenuAction, MenuItem, MenuTarget};

mod overlays;
pub use overlays::Controls;

mod reader;
pub use reader::{ARTICLE_TAIL, DraggedFeed, Quit, Reader, SidebarRow, SmartCounts, Status};

mod rich_text;
pub use rich_text::RichTextView;

mod services;
pub use services::Services;

mod sheets;
pub use sheets::{AddFeed, AddFeedField, Deletion, NameSheet, NameTarget, Sheet};

mod theme;
pub use theme::{MONO, SANS, Shape, Theme};

mod view;
pub use view::{Clamp, Listener, Trailing};

#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
pub use wayland::WaylandBlur;
