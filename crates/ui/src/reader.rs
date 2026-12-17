//! The reader window's state and behaviour. Rendering lives in `view`, the
//! modal sheets in `sheets`, and context menus in `menus`.
//!
//! The UI thread only ever does bounded, in-memory work: it applies ops to
//! the engine's library, renders, and hands ops to the persistence thread.
//! Fetching, parsing, HTML conversion, and fsync all happen elsewhere.

use core::cmp::Reverse;
use core::pin::pin;
use core::time::Duration;
use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use buffer_engine::{Command, Engine};
use buffer_io::{HttpFetcher, Persistence, SystemClock};
use buffer_library::{EntryId, FolderId, Library, Op, OpError, Source, SourceId, View as Filter};
use buffer_model::{ARTICLE_IMAGES_MAX, Article, Block, Clock as _, ENTRIES_MAX, OPML_BYTES_MAX};
use gpui::{
    App, Context, FocusHandle, KeyBinding, KeyDownEvent, ListAlignment, ListState,
    PathPromptOptions, Subscription, Task, UniformListScrollHandle, Window, actions, px,
};

use crate::{AddFeed, Deletion, Frames, Menu, Services, Sheet, Theme};

actions!(
    buffer,
    [
        NextEntry,
        PrevEntry,
        NextSource,
        PrevSource,
        ScrollOrNextUnread,
        PageUp,
        ScrollDown,
        ScrollUp,
        NextUnread,
        PrevUnread,
        OpenInBrowser,
        OpenComments,
        ToggleRead,
        ToggleStar,
        MarkAllRead,
        MarkOlderRead,
        MarkUnreadAndNext,
        MarkAllReadAndNext,
        CollapseFolder,
        ExpandFolder,
        CollapseAll,
        ExpandAll,
        RefreshAll,
        NewFeed,
        NewFolder,
        DeleteSelected,
        ShowToday,
        ShowUnread,
        ShowStarred,
        /// Quits the app; bound to ctrl-q.
        Quit,
    ]
);

/// Key context of the reader when no text field is open.
const READER_CONTEXT: &str = "Reader";
/// Key context while a sheet or menu is open; reader keys are inactive.
const MODAL_CONTEXT: &str = "Modal";

/// Longest the engine pump sleeps; also how often relative dates refresh.
const PUMP_SLEEP_MAX: Duration = Duration::from_secs(60);
/// Shortest the engine pump sleeps, to batch bursts of due fetches.
const PUMP_SLEEP_MIN: Duration = Duration::from_millis(50);
/// Distance of one arrow-key scroll in the article.
const SCROLL_STEP: f32 = 64.0;
/// Fraction of the viewport one page scroll moves, keeping some context.
const PAGE_FRACTION: f32 = 0.85;
/// How long a status message stays up; errors stay longer.
const STATUS_DURATION: Duration = Duration::from_secs(4);
const STATUS_ERROR_DURATION: Duration = Duration::from_secs(10);

/// Space below an article's last block, so its end can be read mid-screen.
pub const ARTICLE_TAIL: f32 = 160.0;

/// One row of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarRow {
    /// A section heading: "Smart Feeds" or "Feeds".
    Heading(&'static str),
    /// A selectable timeline: a smart feed, a folder, or one feed.
    Filter(Filter),
}

/// Unread counts of the smart feeds that need a scan to count.
#[derive(Clone, Copy, Debug, Default)]
pub struct SmartCounts {
    /// Unread entries in Today.
    pub today: u32,
    /// Unread entries among the starred ones.
    pub starred: u32,
}

/// A transient message at the bottom of the window.
#[derive(Clone, Debug)]
pub struct Status {
    /// What to say.
    pub message: String,
    /// Whether it reports a failure, which stays up longer.
    pub is_error: bool,
}

/// A feed being dragged in the sidebar, onto a folder or the top level.
#[derive(Clone, Debug)]
pub struct DraggedFeed {
    /// The feed being dragged.
    pub id: SourceId,
    /// Its name, shown under the pointer.
    pub name: String,
    /// The theme to draw it in.
    pub theme: Theme,
}

/// Everything the reader window owns.
pub struct Reader {
    /// Keyboard focus for the window's shortcuts.
    pub focus: FocusHandle,
    /// The palette for the system appearance and backdrop.
    pub theme: Theme,
    /// The wall clock the engine and dates read.
    pub clock: SystemClock,
    /// The live library and its fetch loop.
    pub engine: Engine,
    fetcher: HttpFetcher,
    persistence: Persistence,

    /// The sidebar's rows, top to bottom.
    pub sidebar: Vec<SidebarRow>,
    /// Folders the user collapsed.
    pub collapsed: BTreeSet<FolderId>,
    /// Every listed feed in sidebar order, collapsed or not; "next unread"
    /// walks it.
    source_order: Vec<SourceId>,
    /// Unread counts of Today and Starred.
    pub counts: SmartCounts,
    /// The timeline shown: a smart feed, a folder, or a feed.
    pub filter: Filter,
    /// The timeline, newest first.
    pub entries: Vec<EntryId>,
    /// The selected entry, shown in the article pane.
    pub selected: Option<EntryId>,
    /// Scroll position of the timeline.
    pub entry_scroll: UniformListScrollHandle,
    /// The article pane: item 0 is the header, then one item per block.
    pub article: ListState,
    /// The article the pane was laid out for.
    article_shown: Option<Arc<Article>>,
    /// Blocks of the shown article whose images render inline; at most
    /// [`ARTICLE_IMAGES_MAX`]. Later images render as links.
    pub inline_images: BTreeSet<usize>,

    /// The open sheet, which takes the keyboard.
    pub sheet: Option<Sheet>,
    /// The open context menu.
    pub menu: Option<Menu>,
    /// The message shown at the bottom, if any.
    pub status: Option<Status>,
    /// Clears `status`; replacing it cancels the previous timer.
    status_timer: Task<()>,

    /// The engine's wake-up loop; dropping it stops the loop.
    pump_task: Task<()>,
    /// Frame timing.
    pub frames: Frames,
    _subscriptions: Vec<Subscription>,
}

impl Reader {
    /// The reader window's root view, on `services`.
    pub fn new(services: Services, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let Services { engine, fetcher, persistence, wake, frames, backdrop } = services;
        let appearance = cx.observe_window_appearance(window, move |this, window, cx| {
            this.theme = Theme::for_appearance(window.appearance(), backdrop);
            cx.notify();
        });
        let quit = cx.on_app_quit(|this, _cx| {
            this.persistence.shutdown();
            async {}
        });
        let mut reader = Self {
            focus: cx.focus_handle(),
            theme: Theme::for_appearance(window.appearance(), backdrop),
            clock: SystemClock::default(),
            engine,
            fetcher,
            persistence,
            sidebar: Vec::new(),
            collapsed: BTreeSet::new(),
            source_order: Vec::new(),
            counts: SmartCounts::default(),
            filter: Filter::Today,
            entries: Vec::new(),
            selected: None,
            entry_scroll: UniformListScrollHandle::new(),
            article: ListState::new(0, ListAlignment::Top, px(1000.0)),
            article_shown: None,
            inline_images: BTreeSet::new(),
            sheet: None,
            menu: None,
            status: None,
            status_timer: Task::ready(()),
            pump_task: Task::ready(()),
            frames,
            _subscriptions: vec![appearance, quit],
        };
        reader.rebuild_sidebar();
        reader.refresh_entries();
        reader.recount();
        reader.pump_task = Self::spawn_pump(wake, cx);
        window.focus(&reader.focus);
        reader
    }

    /// The library as the window shows it.
    #[must_use]
    pub fn library(&self) -> &Library {
        self.engine.library()
    }

    /// Wakes the engine whenever a fetch completes or a fetch falls due.
    fn spawn_pump(wake: flume::Receiver<()>, cx: &mut Context<'_, Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(sleep) = this.update(cx, Self::pump) else { return };
                let timer = cx.background_executor().timer(sleep);
                if wake.is_disconnected() {
                    timer.await;
                } else {
                    futures::future::select(pin!(timer), pin!(wake.recv_async())).await;
                }
            }
        })
    }

    /// Merges finished fetches, starts due ones, and returns how long the
    /// engine can sleep.
    fn pump(&mut self, cx: &mut Context<'_, Self>) -> Duration {
        let now = self.clock.now();
        let ops = self.engine.pump(&mut self.fetcher, now);
        self.after_ops(&ops);
        self.check_finding(cx);
        cx.notify();
        let due = self.engine.next_wakeup().map_or(PUMP_SLEEP_MAX, |due| due.since(now));
        due.clamp(PUMP_SLEEP_MIN, PUMP_SLEEP_MAX)
    }

    /// Runs a user command, then starts any fetch it made due.
    ///
    /// # Errors
    ///
    /// Returns why the library rejected the command; nothing changed.
    pub fn try_run(&mut self, command: Command, cx: &mut Context<'_, Self>) -> Result<(), OpError> {
        let now = self.clock.now();
        let result = self.engine.command(command, now).map(|ops| self.after_ops(&ops));
        self.pump(cx);
        result
    }

    /// Runs a user command, showing why if it was rejected. Returns whether
    /// it changed anything.
    pub fn run(&mut self, command: Command, cx: &mut Context<'_, Self>) -> bool {
        match self.try_run(command, cx) {
            Ok(()) => true,
            Err(OpError::NoChange) => false,
            Err(error) => {
                self.show(error.to_string(), true, cx);
                false
            }
        }
    }

    /// Runs a command without pumping; for use from inside a pump.
    pub fn run_quietly(&mut self, command: Command) {
        if let Ok(ops) = self.engine.command(command, self.clock.now()) {
            self.after_ops(&ops);
        }
    }

    /// Persists applied ops and updates what the UI derives from the library.
    fn after_ops(&mut self, ops: &[Op]) {
        if ops.is_empty() {
            return;
        }
        self.persistence.persist(ops);
        let changes_listing = ops.iter().any(|op| {
            !matches!(op, Op::SetRead { .. } | Op::SetStarred { .. } | Op::MarkRead { .. })
        });
        if changes_listing {
            self.rebuild_sidebar();
            self.refresh_entries();
        }
        self.recount();
        self.sync_article();
    }

    fn recount(&mut self) {
        let library = self.engine.library();
        let now = self.clock.now();
        self.counts = SmartCounts {
            today: library.unread_in(Filter::Today, now),
            starred: library.unread_in(Filter::Starred, now),
        };
    }

    /// The feed Add Feed is still looking for; it stays out of the sidebar.
    fn finding(&self) -> Option<SourceId> {
        match &self.sheet {
            Some(Sheet::AddFeed(AddFeed { finding, .. })) => *finding,
            _ => None,
        }
    }

    /// Sidebar rows: the smart feeds, then top-level feeds, then each folder
    /// and, unless it is collapsed, its feeds; each sorted by name.
    pub fn rebuild_sidebar(&mut self) {
        let library = self.engine.library();
        let hidden = self.finding();
        let mut rows = vec![
            SidebarRow::Heading("Smart Feeds"),
            SidebarRow::Filter(Filter::Today),
            SidebarRow::Filter(Filter::Unread),
            SidebarRow::Filter(Filter::Starred),
            SidebarRow::Heading("Feeds"),
        ];
        let feeds_in = |folder: Option<FolderId>| {
            let mut sources: Vec<&Source> =
                library.sources_in(folder).filter(|source| Some(source.id) != hidden).collect();
            sources.sort_by_cached_key(|source| (source.name().to_lowercase(), source.id));
            sources.into_iter().map(|source| source.id).collect::<Vec<_>>()
        };
        self.source_order.clear();
        let top = feeds_in(None);
        rows.extend(top.iter().map(|id| SidebarRow::Filter(Filter::Source(*id))));
        self.source_order.extend(top);
        let mut folders: Vec<_> = library.folders().collect();
        folders.sort_by_cached_key(|folder| (folder.name.to_lowercase(), folder.id));
        for folder in folders {
            rows.push(SidebarRow::Filter(Filter::Folder(folder.id)));
            let inside = feeds_in(Some(folder.id));
            if !self.collapsed.contains(&folder.id) {
                rows.extend(inside.iter().map(|id| SidebarRow::Filter(Filter::Source(*id))));
            }
            self.source_order.extend(inside);
        }
        let hidden_count = usize::from(hidden.is_some_and(|id| library.source(id).is_some()));
        assert_eq!(self.source_order.len() + hidden_count, library.source_count());
        self.collapsed.retain(|id| library.folder(*id).is_some());
        let gone = match self.filter {
            Filter::Source(id) => library.source(id).is_none(),
            Filter::Folder(id) => library.folder(id).is_none(),
            Filter::All | Filter::Unread | Filter::Starred | Filter::Today => false,
        };
        self.sidebar = rows;
        if gone {
            self.set_filter(Filter::Today);
        }
    }

    /// Re-lists the timeline for the current filter, keeping the selection.
    fn refresh_entries(&mut self) {
        let library = self.engine.library();
        let mut entries = library.entries_in(self.filter, self.clock.now());
        if self.filter == Filter::Unread {
            // Entries read during this visit stay listed until the view changes,
            // so the timeline does not jump under the reader.
            let listed: BTreeSet<EntryId> = entries.iter().copied().collect();
            let read_here = self.entries.iter().copied();
            entries.extend(
                read_here.filter(|id| !listed.contains(id) && library.entry(*id).is_some()),
            );
            entries.sort_unstable_by_key(|id| {
                let published = library.entry(*id).map(|entry| entry.published);
                (Reverse(published), Reverse(*id))
            });
        }
        assert!(entries.len() <= ENTRIES_MAX);
        self.entries = entries;
        if self.selected.is_some_and(|id| library.entry(id).is_none()) {
            self.selected = None;
        }
    }

    /// Lays the article pane out again if the shown article changed.
    fn sync_article(&mut self) {
        let article = self
            .selected
            .and_then(|id| self.engine.library().entry(id))
            .map(|entry| &entry.article);
        let same = match (article, &self.article_shown) {
            (Some(article), Some(shown)) => Arc::ptr_eq(article, shown),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.article_shown = article.cloned();
        let blocks = self.article_shown.as_ref().map_or(&[][..], |article| &article.blocks[..]);
        self.inline_images = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, Block::Image { .. }))
            .map(|(index, _)| index)
            .take(ARTICLE_IMAGES_MAX)
            .collect();
        let items = if self.article_shown.is_some() { 1 + blocks.len() } else { 0 };
        self.article.reset(items);
    }

    /// Shows a timeline and selects nothing in it.
    pub fn set_filter(&mut self, filter: Filter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.entries.clear();
        self.refresh_entries();
        // The article pane shows only an article of this timeline.
        if self.selected_index().is_none() {
            self.selected = None;
            self.sync_article();
        }
        self.reveal_row(0);
    }

    /// Shows a timeline, scrolled to the top, and redraws.
    pub fn select_filter(&mut self, filter: Filter, cx: &mut Context<'_, Self>) {
        self.set_filter(filter);
        cx.notify();
    }

    /// Shows an entry and marks it read.
    pub fn select_entry(&mut self, id: EntryId, cx: &mut Context<'_, Self>) {
        self.selected = Some(id);
        if let Some(index) = self.entries.iter().position(|listed| *listed == id) {
            self.reveal_row(index);
        }
        if self.is_unread(id) {
            self.run(Command::SetRead(id, true), cx);
        }
        self.sync_article();
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected?;
        self.entries.iter().position(|listed| *listed == id)
    }

    fn move_entry(&mut self, step: isize, cx: &mut Context<'_, Self>) {
        if self.entries.is_empty() {
            return;
        }
        let last = self.entries.len() - 1;
        let next = match self.selected_index() {
            None => 0,
            Some(index) => index.saturating_add_signed(step).min(last),
        };
        if let Some(&id) = self.entries.get(next) {
            self.select_entry(id, cx);
        }
    }

    /// The selectable sidebar rows, in order.
    fn visible_filters(&self) -> Vec<Filter> {
        let rows = self.sidebar.iter();
        rows.filter_map(|row| match row {
            SidebarRow::Filter(filter) => Some(*filter),
            SidebarRow::Heading(_) => None,
        })
        .collect()
    }

    fn move_filter(&mut self, step: isize, cx: &mut Context<'_, Self>) {
        let filters = self.visible_filters();
        let current = filters.iter().position(|filter| *filter == self.filter).unwrap_or(0);
        let next = current.saturating_add_signed(step).min(filters.len().saturating_sub(1));
        if let Some(&filter) = filters.get(next) {
            self.select_filter(filter, cx);
        }
    }

    /// Whether an entry exists and is unread.
    pub fn is_unread(&self, id: EntryId) -> bool {
        self.engine.library().entry(id).is_some_and(|entry| !entry.read)
    }

    /// The next unread entry in the timeline after the selection, wrapping
    /// around; never the selection itself.
    fn unread_after_selection(&self) -> Option<EntryId> {
        let start = self.selected_index().map_or(0, |index| index + 1);
        let (before, after) = self.entries.split_at(start);
        after
            .iter()
            .chain(before)
            .copied()
            .find(|id| Some(*id) != self.selected && self.is_unread(*id))
    }

    fn unread_before_selection(&self) -> Option<EntryId> {
        let end = self.selected_index()?;
        self.entries[..end].iter().rev().copied().find(|id| self.is_unread(*id))
    }

    /// `NetNewsWire`'s next unread: the next unread entry in this timeline,
    /// else the first unread entry of the next feed that has one.
    pub fn next_unread(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.unread_after_selection() {
            self.select_entry(id, cx);
        } else if !self.next_unread_source(cx) {
            self.show("No unread articles", false, cx);
        }
    }

    fn prev_unread(&mut self, cx: &mut Context<'_, Self>) {
        match self.unread_before_selection() {
            Some(id) => self.select_entry(id, cx),
            None => self.show("No earlier unread articles", false, cx),
        }
    }

    /// Opens the next feed in sidebar order that has unread entries and
    /// selects its newest unread one. Returns whether there was one.
    fn next_unread_source(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let library = self.engine.library();
        let current = match self.filter {
            Filter::Source(id) => self.source_order.iter().position(|source| *source == id),
            _ => None,
        };
        let start = current.map_or(0, |index| index + 1);
        let (before, after) = self.source_order.split_at(start);
        let unread = |id: &&SourceId| library.source(**id).is_some_and(|source| source.unread > 0);
        let Some(&source) = after.iter().chain(before).find(unread) else { return false };
        self.reveal_source(source, cx);
        if let Some(id) = self.entries.iter().copied().find(|id| self.is_unread(*id)) {
            self.select_entry(id, cx);
        }
        true
    }

    /// Selects a feed in the sidebar, expanding its folder if needed.
    pub fn reveal_source(&mut self, id: SourceId, cx: &mut Context<'_, Self>) {
        let folder = self.engine.library().source(id).and_then(|source| source.folder);
        if let Some(folder) = folder
            && self.collapsed.remove(&folder)
        {
            self.rebuild_sidebar();
        }
        self.select_filter(Filter::Source(id), cx);
    }

    /// Space: page down through the article, then on to the next unread.
    fn scroll_or_next_unread(&mut self, cx: &mut Context<'_, Self>) {
        if self.selected.is_some() && !self.article_at_end() {
            self.scroll_article(self.page_height());
            cx.notify();
        } else {
            self.next_unread(cx);
        }
    }

    /// Whether the end of the article's text is on screen.
    fn article_at_end(&self) -> bool {
        let last = self.article.item_count().saturating_sub(1);
        let viewport = self.article.viewport_bounds();
        // An unmeasured last item has never been near the viewport.
        self.article
            .bounds_for_item(last)
            .is_some_and(|item| item.bottom() - px(ARTICLE_TAIL) <= viewport.bottom() + px(1.0))
    }

    fn scroll_article(&self, distance: f32) {
        self.article.scroll_by(px(distance));
    }

    fn page_height(&self) -> f32 {
        f32::from(self.article.viewport_bounds().size.height) * PAGE_FRACTION
    }

    /// Shows a message at the bottom of the window for a few seconds.
    pub fn show(&mut self, message: impl Into<String>, is_error: bool, cx: &mut Context<'_, Self>) {
        self.status = Some(Status { message: message.into(), is_error });
        let duration = if is_error { STATUS_ERROR_DURATION } else { STATUS_DURATION };
        self.status_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |reader, cx| {
                reader.status = None;
                cx.notify();
            })
            .ok();
        });
    }

    fn selected_url(&self, comments: bool) -> Option<String> {
        let entry = self.engine.library().entry(self.selected?)?;
        match (comments, &entry.hn) {
            (true, Some(hn)) => Some(hn.comments_url()),
            _ => entry.url.clone(),
        }
    }

    /// Opens the selected entry, or its discussion, in the browser.
    pub fn open_selected(&mut self, comments: bool, cx: &mut Context<'_, Self>) {
        if self.selected.is_none() {
            return;
        }
        match self.selected_url(comments) {
            Some(url) => cx.open_url(&url),
            None => self.show("This article has no link", true, cx),
        }
        cx.notify();
    }

    /// Toggles the selected entry's read state.
    pub fn toggle_read_selected(&mut self, cx: &mut Context<'_, Self>) {
        let Some(id) = self.selected else { return };
        let Some(read) = self.engine.library().entry(id).map(|entry| entry.read) else { return };
        self.run(Command::SetRead(id, !read), cx);
    }

    /// Toggles the selected entry's star.
    pub fn toggle_star_selected(&mut self, cx: &mut Context<'_, Self>) {
        let Some(id) = self.selected else { return };
        let Some(starred) = self.engine.library().entry(id).map(|entry| entry.starred) else {
            return;
        };
        self.run(Command::SetStarred(id, !starred), cx);
    }

    /// Marks the whole timeline read.
    pub fn mark_all_read(&mut self, cx: &mut Context<'_, Self>) {
        self.run(Command::MarkRead(self.entries.clone()), cx);
        cx.notify();
    }

    /// Marks every entry below the selection, which are older, read.
    fn mark_older_read(&mut self, cx: &mut Context<'_, Self>) {
        let Some(index) = self.selected_index() else { return };
        let older = self.entries[index + 1..].to_vec();
        self.run(Command::MarkRead(older), cx);
        cx.notify();
    }

    fn mark_unread_and_next(&mut self, cx: &mut Context<'_, Self>) {
        let Some(id) = self.selected else { return };
        if !self.is_unread(id) {
            self.run(Command::SetRead(id, false), cx);
        }
        self.next_unread(cx);
    }

    fn mark_all_read_and_next(&mut self, cx: &mut Context<'_, Self>) {
        self.mark_all_read(cx);
        if !self.next_unread_source(cx) {
            self.show("No unread articles", false, cx);
        }
    }

    /// The folder of the selected sidebar row: the folder itself, or the
    /// folder a selected feed is in.
    pub fn selected_folder(&self) -> Option<FolderId> {
        match self.filter {
            Filter::Folder(id) => Some(id),
            Filter::Source(id) => self.engine.library().source(id).and_then(|source| source.folder),
            Filter::All | Filter::Unread | Filter::Starred | Filter::Today => None,
        }
    }

    /// Collapses or expands one folder in the sidebar.
    pub fn set_collapsed(&mut self, folder: FolderId, collapse: bool, cx: &mut Context<'_, Self>) {
        if collapse {
            // A collapsing folder takes the selection of its hidden feeds.
            if matches!(self.filter, Filter::Source(_)) && self.selected_folder() == Some(folder) {
                self.set_filter(Filter::Folder(folder));
            }
            self.collapsed.insert(folder);
        } else {
            self.collapsed.remove(&folder);
        }
        self.rebuild_sidebar();
        cx.notify();
    }

    /// Collapses an expanded folder, or expands a collapsed one.
    pub fn toggle_folder(&mut self, folder: FolderId, cx: &mut Context<'_, Self>) {
        let collapse = !self.collapsed.contains(&folder);
        self.set_collapsed(folder, collapse, cx);
    }

    fn set_all_collapsed(&mut self, collapse: bool, cx: &mut Context<'_, Self>) {
        let folders: Vec<FolderId> = self.engine.library().folders().map(|f| f.id).collect();
        for folder in folders {
            self.set_collapsed(folder, collapse, cx);
        }
    }

    /// Moves a feed into a folder, or to the top level, as dropped.
    pub fn move_feed(
        &mut self,
        id: SourceId,
        folder: Option<FolderId>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.run(Command::MoveSource(id, folder), cx) {
            if let Some(folder) = folder {
                self.collapsed.remove(&folder);
            }
            self.rebuild_sidebar();
        }
        cx.notify();
    }

    /// Fetches every feed now.
    pub fn refresh_all(&mut self, cx: &mut Context<'_, Self>) {
        if self.engine.library().source_count() == 0 {
            return;
        }
        self.run(Command::Refresh(None), cx);
        cx.notify();
    }

    /// Delete: asks to confirm deleting the selected feed or folder.
    fn delete_selected(&mut self, cx: &mut Context<'_, Self>) {
        let deletion = match self.filter {
            Filter::Source(id) => Deletion::Source(id),
            Filter::Folder(id) => Deletion::Folder(id),
            Filter::All | Filter::Unread | Filter::Starred | Filter::Today => return,
        };
        self.confirm_delete(deletion, cx);
    }

    /// Import Subscriptions: picks an OPML file, then reads and parses it
    /// off the UI thread.
    pub fn import_opml(cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    let message = format!("Couldn’t open the file picker: {error}");
                    this.update(cx, |reader, cx| reader.show(message, true, cx)).ok();
                    return;
                }
                Ok(Ok(None)) | Err(_) => None, // Cancelled.
            };
            let Some(path) = path else { return };
            let read = cx.background_executor().spawn(async move { Self::read_opml(&path) }).await;
            this.update(cx, |reader, cx| reader.finish_import(read, cx)).ok();
        })
        .detach();
    }

    fn finish_import(
        &mut self,
        result: Result<buffer_opml::OpmlImport, String>,
        cx: &mut Context<'_, Self>,
    ) {
        let import = match result {
            Ok(import) => import,
            Err(error) => return self.show(error, true, cx),
        };
        let before = self.engine.library().source_count();
        self.run(Command::Import(import.feeds), cx);
        let added = self.engine.library().source_count() - before;
        let mut message = match added {
            0 => "You already follow every feed in that file.".to_owned(),
            1 => "Imported 1 feed.".to_owned(),
            _ => format!("Imported {added} feeds."),
        };
        if import.skipped > 0 {
            message = format!("{message} Skipped {} that were not valid.", import.skipped);
        }
        self.show(message, false, cx);
        cx.notify();
    }

    /// Export Subscriptions: writes OPML to a file the user picks.
    pub fn export_opml(&mut self, cx: &mut Context<'_, Self>) {
        let library = self.engine.library();
        let count = library.source_count();
        if count == 0 {
            return self.show("There are no subscriptions to export.", true, cx);
        }
        let document = buffer_opml::Opml::export(library);
        let dir =
            dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        let picked = cx.prompt_for_new_path(&dir, Some("Subscriptions.opml"));
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(path))) => path,
                Ok(Err(error)) => {
                    let message = format!("Couldn’t open the file picker: {error}");
                    this.update(cx, |reader, cx| reader.show(message, true, cx)).ok();
                    return;
                }
                Ok(Ok(None)) | Err(_) => return, // Cancelled.
            };
            let write = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, document).map(|()| path) })
                .await;
            let (message, is_error) = match write {
                Ok(path) => (format!("Exported {count} feeds to {}.", path.display()), false),
                Err(error) => (format!("Couldn’t export: {error}"), true),
            };
            this.update(cx, |reader, cx| reader.show(message, is_error, cx)).ok();
        })
        .detach();
    }

    /// Keys while a sheet or menu is open; they get every key first.
    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.menu.is_some() {
            self.menu_key(&event.keystroke.key, cx);
            cx.stop_propagation();
        } else if self.sheet.is_some() {
            if self.sheet_key(&event.keystroke, cx) {
                cx.stop_propagation();
            }
            cx.notify();
        }
    }

    /// Registers every action handler on the root element.
    pub fn bind_actions(root: gpui::Div, cx: &mut Context<'_, Self>) -> gpui::Div {
        use gpui::InteractiveElement as _;
        root.on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &NextEntry, _, cx| this.move_entry(1, cx)))
            .on_action(cx.listener(|this, _: &PrevEntry, _, cx| this.move_entry(-1, cx)))
            .on_action(cx.listener(|this, _: &NextSource, _, cx| this.move_filter(1, cx)))
            .on_action(cx.listener(|this, _: &PrevSource, _, cx| this.move_filter(-1, cx)))
            .on_action(
                cx.listener(|this, _: &ScrollOrNextUnread, _, cx| this.scroll_or_next_unread(cx)),
            )
            .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                this.scroll_article(-this.page_height());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| {
                this.scroll_article(SCROLL_STEP);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| {
                this.scroll_article(-SCROLL_STEP);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NextUnread, _, cx| this.next_unread(cx)))
            .on_action(cx.listener(|this, _: &PrevUnread, _, cx| this.prev_unread(cx)))
            .on_action(cx.listener(|this, _: &OpenInBrowser, _, cx| this.open_selected(false, cx)))
            .on_action(cx.listener(|this, _: &OpenComments, _, cx| this.open_selected(true, cx)))
            .on_action(cx.listener(|this, _: &ToggleRead, _, cx| this.toggle_read_selected(cx)))
            .on_action(cx.listener(|this, _: &ToggleStar, _, cx| this.toggle_star_selected(cx)))
            .on_action(cx.listener(|this, _: &MarkAllRead, _, cx| this.mark_all_read(cx)))
            .on_action(cx.listener(|this, _: &MarkOlderRead, _, cx| this.mark_older_read(cx)))
            .on_action(
                cx.listener(|this, _: &MarkUnreadAndNext, _, cx| this.mark_unread_and_next(cx)),
            )
            .on_action(
                cx.listener(|this, _: &MarkAllReadAndNext, _, cx| this.mark_all_read_and_next(cx)),
            )
            .on_action(cx.listener(|this, _: &CollapseFolder, _, cx| {
                if let Some(folder) = this.selected_folder() {
                    this.set_collapsed(folder, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExpandFolder, _, cx| {
                if let Some(folder) = this.selected_folder() {
                    this.set_collapsed(folder, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CollapseAll, _, cx| this.set_all_collapsed(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAll, _, cx| this.set_all_collapsed(false, cx)))
            .on_action(cx.listener(|this, _: &RefreshAll, _, cx| this.refresh_all(cx)))
            .on_action(cx.listener(|this, _: &NewFeed, _, cx| this.open_add_feed(cx)))
            .on_action(cx.listener(|this, _: &NewFolder, _, cx| {
                this.open_name_sheet(crate::NameTarget::NewFolder, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteSelected, _, cx| this.delete_selected(cx)))
            .on_action(
                cx.listener(|this, _: &ShowToday, _, cx| this.select_filter(Filter::Today, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowUnread, _, cx| this.select_filter(Filter::Unread, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowStarred, _, cx| this.select_filter(Filter::Starred, cx)),
            )
    }

    /// The key context for the root element.
    pub fn key_context(&self) -> &'static str {
        if self.sheet.is_some() || self.menu.is_some() { MODAL_CONTEXT } else { READER_CONTEXT }
    }
}

impl Reader {
    /// The keymap: `NetNewsWire`'s single-key shortcuts, plus vim-style extras
    /// where they do not clash. Reader keys only apply when no text field is open.
    pub fn bind_keys(cx: &mut App) {
        let reader = Some(READER_CONTEXT);
        cx.bind_keys([
            // Moving through the timeline and the sidebar.
            KeyBinding::new("down", NextEntry, reader),
            KeyBinding::new("j", NextEntry, reader),
            KeyBinding::new("up", PrevEntry, reader),
            KeyBinding::new("z", NextSource, reader),
            KeyBinding::new("]", NextSource, reader),
            KeyBinding::new("shift-j", NextSource, reader),
            KeyBinding::new("a", PrevSource, reader),
            KeyBinding::new("[", PrevSource, reader),
            KeyBinding::new("shift-k", PrevSource, reader),
            // Reading.
            KeyBinding::new("space", ScrollOrNextUnread, reader),
            KeyBinding::new("shift-space", PageUp, reader),
            KeyBinding::new("ctrl-e", ScrollDown, reader),
            KeyBinding::new("ctrl-y", ScrollUp, reader),
            KeyBinding::new("n", NextUnread, reader),
            KeyBinding::new("+", NextUnread, reader),
            KeyBinding::new("shift-=", NextUnread, reader),
            KeyBinding::new("-", PrevUnread, reader),
            KeyBinding::new("b", OpenInBrowser, reader),
            KeyBinding::new("enter", OpenInBrowser, reader),
            KeyBinding::new("c", OpenComments, reader),
            // Marking.
            KeyBinding::new("r", ToggleRead, reader),
            KeyBinding::new("u", ToggleRead, reader),
            KeyBinding::new("s", ToggleStar, reader),
            KeyBinding::new("k", MarkAllRead, reader),
            KeyBinding::new("o", MarkOlderRead, reader),
            KeyBinding::new("m", MarkUnreadAndNext, reader),
            KeyBinding::new("l", MarkAllReadAndNext, reader),
            // Folders.
            KeyBinding::new(",", CollapseFolder, reader),
            KeyBinding::new(".", ExpandFolder, reader),
            KeyBinding::new(";", CollapseAll, reader),
            KeyBinding::new("'", ExpandAll, reader),
            // Subscriptions.
            KeyBinding::new("shift-r", RefreshAll, reader),
            KeyBinding::new("secondary-r", RefreshAll, reader),
            KeyBinding::new("secondary-n", NewFeed, reader),
            KeyBinding::new("secondary-shift-n", NewFolder, reader),
            KeyBinding::new("delete", DeleteSelected, reader),
            KeyBinding::new("backspace", DeleteSelected, reader),
            // Smart feeds.
            KeyBinding::new("1", ShowToday, reader),
            KeyBinding::new("2", ShowUnread, reader),
            KeyBinding::new("3", ShowStarred, reader),
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("cmd-q", Quit, None),
        ]);
    }

    /// Reads at most [`OPML_BYTES_MAX`] (plus one, to detect larger files) and
    /// parses it.
    fn read_opml(path: &Path) -> Result<buffer_opml::OpmlImport, String> {
        let file = std::fs::File::open(path)
            .map_err(|error| format!("Couldn’t open {}: {error}", path.display()))?;
        let limit = u64::try_from(OPML_BYTES_MAX).unwrap_or(u64::MAX).saturating_add(1);
        let mut bytes = Vec::new();
        file.take(limit)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Couldn’t read {}: {error}", path.display()))?;
        buffer_opml::Opml::parse(&bytes).map_err(|error| error.to_string())
    }
}
