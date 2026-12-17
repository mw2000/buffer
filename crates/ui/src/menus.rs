//! Context menus, with `NetNewsWire`'s items for each kind of row.
//!
//! A menu is plain data: its items and where it opened. `view` draws it and
//! routes clicks and keys back here, to [`Reader::choose`].

use buffer_engine::Command;
use buffer_library::{EntryId, FolderId, SourceId, View as Filter};
use buffer_model::Clock as _;
use gpui::{ClipboardItem, Context, Pixels, Point};

use crate::{Deletion, NameTarget, Reader};

/// Maximum number of items in one menu.
const MENU_ITEMS_MAX: usize = 16;

/// What a menu item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// Open the Add Feed sheet.
    NewFeed,
    /// Open the New Folder sheet.
    NewFolder,
    /// Pick an OPML file and subscribe to its feeds.
    ImportOpml,
    /// Save the subscriptions as an OPML file.
    ExportOpml,
    /// Mark every entry of a timeline read.
    MarkAllRead(Filter),
    /// Open a URL in the browser.
    OpenUrl(String),
    /// Copy a URL to the clipboard.
    CopyUrl(String),
    /// Open the Rename sheet.
    Rename(NameTarget),
    /// Ask before deleting a feed or folder.
    Delete(Deletion),
    /// Mark one entry read or unread.
    SetRead(EntryId, bool),
    /// Star or unstar one entry.
    SetStarred(EntryId, bool),
    /// Mark the entries listed above (`true`) or below an entry read.
    MarkAround(EntryId, bool),
    /// Show a feed's timeline.
    SelectInSidebar(SourceId),
}

/// One row of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItem {
    /// A labelled item and what choosing it does.
    Action(String, MenuAction),
    /// A divider between groups of items.
    Separator,
}

/// An open menu.
#[derive(Clone, Debug)]
pub struct Menu {
    /// Window position of its top-left corner.
    pub position: Point<Pixels>,
    /// Its rows, top to bottom.
    pub items: Vec<MenuItem>,
    /// The item under the keyboard, an index into `items`.
    pub highlighted: Option<usize>,
}

/// What was right-clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// A sidebar row.
    Sidebar(Filter),
    /// The sidebar outside any row.
    SidebarSpace,
    /// A timeline row.
    Entry(EntryId),
    /// The toolbar's + button.
    AddButton,
}

impl Reader {
    /// Opens the menu for `target` at `position`, if it has any items.
    pub fn open_menu(
        &mut self,
        target: MenuTarget,
        position: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.sheet.is_some() {
            return;
        }
        let mut items = self.menu_items(target);
        while items.last() == Some(&MenuItem::Separator) {
            items.pop();
        }
        assert!(items.len() <= MENU_ITEMS_MAX);
        self.menu = (!items.is_empty()).then_some(Menu { position, items, highlighted: None });
        cx.notify();
    }

    fn menu_items(&self, target: MenuTarget) -> Vec<MenuItem> {
        match target {
            MenuTarget::SidebarSpace => vec![
                Menu::item("New Feed…", MenuAction::NewFeed),
                Menu::item("New Folder…", MenuAction::NewFolder),
            ],
            MenuTarget::AddButton => vec![
                Menu::item("New Feed…", MenuAction::NewFeed),
                Menu::item("New Folder…", MenuAction::NewFolder),
                MenuItem::Separator,
                Menu::item("Import Subscriptions…", MenuAction::ImportOpml),
                Menu::item("Export Subscriptions…", MenuAction::ExportOpml),
            ],
            MenuTarget::Sidebar(Filter::Source(id)) => self.feed_items(id),
            MenuTarget::Sidebar(Filter::Folder(id)) => self.folder_items(id),
            MenuTarget::Sidebar(filter) => self.mark_all_read_item(filter).into_iter().collect(),
            MenuTarget::Entry(id) => self.entry_items(id),
        }
    }

    fn mark_all_read_item(&self, filter: Filter) -> Option<MenuItem> {
        let unread = self.engine.library().unread_in(filter, self.clock.now());
        (unread > 0).then(|| Menu::item("Mark All as Read", MenuAction::MarkAllRead(filter)))
    }

    fn feed_items(&self, id: SourceId) -> Vec<MenuItem> {
        let Some(source) = self.engine.library().source(id) else { return Vec::new() };
        let mut items = Vec::new();
        if let Some(mark) = self.mark_all_read_item(Filter::Source(id)) {
            items.extend([mark, MenuItem::Separator]);
        }
        if let Some(home) = &source.site_url {
            items.extend([
                Menu::item("Open Home Page", MenuAction::OpenUrl(home.clone())),
                MenuItem::Separator,
            ]);
        }
        items.push(Menu::item("Copy Feed URL", MenuAction::CopyUrl(source.kind.feed_url())));
        if let Some(home) = &source.site_url {
            items.push(Menu::item("Copy Home Page URL", MenuAction::CopyUrl(home.clone())));
        }
        items.extend([
            MenuItem::Separator,
            Menu::item("Rename…", MenuAction::Rename(NameTarget::Source(id))),
            Menu::item("Delete…", MenuAction::Delete(Deletion::Source(id))),
        ]);
        items
    }

    fn folder_items(&self, id: FolderId) -> Vec<MenuItem> {
        let mut items = Vec::new();
        if let Some(mark) = self.mark_all_read_item(Filter::Folder(id)) {
            items.extend([mark, MenuItem::Separator]);
        }
        items.extend([
            Menu::item("Rename…", MenuAction::Rename(NameTarget::Folder(id))),
            Menu::item("Delete…", MenuAction::Delete(Deletion::Folder(id))),
        ]);
        items
    }

    fn entry_items(&self, id: EntryId) -> Vec<MenuItem> {
        let library = self.engine.library();
        let Some(entry) = library.entry(id) else { return Vec::new() };
        let index = self.entries.iter().position(|listed| *listed == id);
        let unread = |range: &[EntryId]| range.iter().any(|id| self.is_unread(*id));
        let (above, below) = index.map_or((false, false), |index| {
            (unread(&self.entries[..index]), unread(&self.entries[index + 1..]))
        });
        let mut items = vec![
            if entry.read {
                Menu::item("Mark as Unread", MenuAction::SetRead(id, false))
            } else {
                Menu::item("Mark as Read", MenuAction::SetRead(id, true))
            },
            if entry.starred {
                Menu::item("Mark as Unstarred", MenuAction::SetStarred(id, false))
            } else {
                Menu::item("Mark as Starred", MenuAction::SetStarred(id, true))
            },
        ];
        if above {
            items.push(Menu::item("Mark Above as Read", MenuAction::MarkAround(id, true)));
        }
        if below {
            items.push(Menu::item("Mark Below as Read", MenuAction::MarkAround(id, false)));
        }
        if let Some(source) = library.source(entry.source) {
            let name = source.name();
            items.extend([
                MenuItem::Separator,
                Menu::item(
                    format!("Select “{name}” in Sidebar"),
                    MenuAction::SelectInSidebar(source.id),
                ),
            ]);
            if source.unread > 0 {
                let filter = Filter::Source(source.id);
                items.push(Menu::item(
                    format!("Mark All as Read in “{name}”"),
                    MenuAction::MarkAllRead(filter),
                ));
            }
        }
        if let Some(url) = &entry.url {
            items.extend([
                MenuItem::Separator,
                Menu::item("Open in Browser", MenuAction::OpenUrl(url.clone())),
                Menu::item("Copy Article URL", MenuAction::CopyUrl(url.clone())),
            ]);
        }
        items
    }

    /// Runs a menu item and closes the menu.
    pub fn choose(&mut self, action: MenuAction, cx: &mut Context<'_, Self>) {
        self.menu = None;
        match action {
            MenuAction::NewFeed => self.open_add_feed(cx),
            MenuAction::NewFolder => self.open_name_sheet(NameTarget::NewFolder, cx),
            MenuAction::ImportOpml => Self::import_opml(cx),
            MenuAction::ExportOpml => self.export_opml(cx),
            MenuAction::MarkAllRead(filter) => {
                let entries = self.engine.library().entries_in(filter, self.clock.now());
                self.run(Command::MarkRead(entries), cx);
            }
            MenuAction::OpenUrl(url) => cx.open_url(&url),
            MenuAction::CopyUrl(url) => cx.write_to_clipboard(ClipboardItem::new_string(url)),
            MenuAction::Rename(target) => self.open_name_sheet(target, cx),
            MenuAction::Delete(deletion) => self.confirm_delete(deletion, cx),
            MenuAction::SetRead(id, read) => {
                self.run(Command::SetRead(id, read), cx);
            }
            MenuAction::SetStarred(id, starred) => {
                self.run(Command::SetStarred(id, starred), cx);
            }
            MenuAction::MarkAround(id, above) => {
                let Some(index) = self.entries.iter().position(|listed| *listed == id) else {
                    return;
                };
                let range = if above { &self.entries[..index] } else { &self.entries[index + 1..] };
                self.run(Command::MarkRead(range.to_vec()), cx);
            }
            MenuAction::SelectInSidebar(id) => self.reveal_source(id, cx),
        }
        cx.notify();
    }

    /// Arrow keys, Return, and Escape while a menu is open.
    pub fn menu_key(&mut self, key: &str, cx: &mut Context<'_, Self>) {
        let Some(menu) = &mut self.menu else { return };
        let actions: Vec<usize> = menu
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item, MenuItem::Action(..)))
            .map(|(index, _)| index)
            .collect();
        let current = menu.highlighted.and_then(|h| actions.iter().position(|index| *index == h));
        match key {
            "escape" => self.menu = None,
            "down" => {
                let next = current.map_or(0, |at| (at + 1).min(actions.len() - 1));
                menu.highlighted = actions.get(next).copied();
            }
            "up" => {
                let next = current.map_or(actions.len() - 1, |at| at.saturating_sub(1));
                menu.highlighted = actions.get(next).copied();
            }
            "enter" => {
                let chosen = menu.highlighted.and_then(|index| menu.items.get(index)).cloned();
                match chosen {
                    Some(MenuItem::Action(_, action)) => self.choose(action, cx),
                    _ => self.menu = None,
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Menu {
    fn item(label: impl Into<String>, action: MenuAction) -> MenuItem {
        MenuItem::Action(label.into(), action)
    }
}
