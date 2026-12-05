//! The reader window's state and behaviour. Rendering lives in `view`.
//!
//! The UI thread only ever does bounded, in-memory work: it applies ops to
//! the engine's library, renders, and hands ops to the persistence thread.
//! Fetching, parsing, HTML conversion, and fsync all happen elsewhere.

use core::cmp::Reverse;
use core::pin::pin;
use core::time::Duration;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use buffer_core::article::{Article, Block};
use buffer_core::engine::{Command, Engine};
use buffer_core::library::{EntryId, Op, OpError, SourceId, View as Filter};
use buffer_core::limits::{ARTICLE_IMAGES_MAX, ENTRIES_MAX, INPUT_BYTES_MAX};
use buffer_core::opml;
use buffer_core::source::{SourceGroup, SourceInput, parse_input};
use buffer_core::text::truncated;
use buffer_core::time::Clock as _;
use gpui::{
    App, Context, FocusHandle, KeyBinding, KeyDownEvent, ListAlignment, ListState, ScrollStrategy,
    Subscription, Task, UniformListScrollHandle, Window, actions, px,
};

use crate::clock::SystemClock;
use crate::fetcher::HttpFetcher;
use crate::storage::Persistence;
use crate::theme::Theme;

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
        AddSource,
        RemoveSource,
        ShowToday,
        ShowUnread,
        ShowStarred,
        Quit,
    ]
);

/// Key context of the reader when no text field is open.
const READER_CONTEXT: &str = "Reader";
/// Key context while the add-source field is open; reader keys are inactive.
pub const INPUT_CONTEXT: &str = "AddSource";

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
        KeyBinding::new("secondary-n", AddSource, reader),
        KeyBinding::new("shift-x", RemoveSource, reader),
        KeyBinding::new("delete", RemoveSource, reader),
        KeyBinding::new("backspace", RemoveSource, reader),
        // Smart feeds.
        KeyBinding::new("1", ShowToday, reader),
        KeyBinding::new("2", ShowUnread, reader),
        KeyBinding::new("3", ShowStarred, reader),
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
}

/// Space below an article's last block, so its end can be read mid-screen.
pub const ARTICLE_TAIL: f32 = 160.0;

/// One row of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarRow {
    /// A section heading: "Smart Feeds" or "Feeds".
    Heading(&'static str),
    /// A selectable timeline: a smart feed, a folder, or one source.
    Filter(Filter),
}

/// Unread counts of the smart feeds that need a scan to count.
#[derive(Clone, Copy, Debug, Default)]
pub struct SmartCounts {
    pub today: u32,
    pub starred: u32,
}

/// A transient message at the bottom of the window.
#[derive(Clone, Debug)]
pub struct Status {
    pub message: String,
    pub is_error: bool,
}

/// The add-source field.
#[derive(Clone, Debug, Default)]
pub struct InputField {
    pub text: String,
    pub error: Option<String>,
    /// An OPML file is being read.
    pub busy: bool,
}

/// Everything the reader window owns.
pub struct Reader {
    pub focus: FocusHandle,
    pub theme: Theme,
    pub clock: SystemClock,
    pub engine: Engine,
    fetcher: HttpFetcher,
    persistence: Persistence,

    pub sidebar: Vec<SidebarRow>,
    /// Folders the user collapsed.
    pub collapsed: BTreeSet<SourceGroup>,
    /// Every source in sidebar order, collapsed or not; "next unread" walks it.
    source_order: Vec<SourceId>,
    pub counts: SmartCounts,
    pub filter: Filter,
    /// The timeline, newest first.
    pub entries: Vec<EntryId>,
    pub selected: Option<EntryId>,
    pub entry_scroll: UniformListScrollHandle,
    /// The article pane: item 0 is the header, then one item per block.
    pub article: ListState,
    /// The article the pane was laid out for.
    article_shown: Option<Arc<Article>>,
    /// Blocks of the shown article whose images render inline; at most
    /// [`ARTICLE_IMAGES_MAX`]. Later images render as links.
    pub inline_images: BTreeSet<usize>,

    pub input: Option<InputField>,
    pub status: Option<Status>,
    /// Clears `status`; replacing it cancels the previous timer.
    status_timer: Task<()>,
    pending_removal: Option<SourceId>,

    /// The engine's wake-up loop; dropping it stops the loop.
    pump_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Reader {
    /// Creates the reader. `wake` fires whenever a fetch completes.
    pub fn new(
        engine: Engine,
        fetcher: HttpFetcher,
        persistence: Persistence,
        wake: flume::Receiver<()>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            this.theme = Theme::for_appearance(window.appearance());
            cx.notify();
        });
        let quit = cx.on_app_quit(|this, _cx| {
            this.persistence.shutdown();
            async {}
        });
        let mut reader = Self {
            focus: cx.focus_handle(),
            theme: Theme::for_appearance(window.appearance()),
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
            input: None,
            status: None,
            status_timer: Task::ready(()),
            pending_removal: None,
            pump_task: Task::ready(()),
            _subscriptions: vec![appearance, quit],
        };
        reader.rebuild_sidebar();
        reader.refresh_entries();
        reader.recount();
        reader.pump_task = Self::spawn_pump(wake, cx);
        window.focus(&reader.focus);
        reader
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
        cx.notify();
        let due = self.engine.next_wakeup().map_or(PUMP_SLEEP_MAX, |due| due.since(now));
        due.clamp(PUMP_SLEEP_MIN, PUMP_SLEEP_MAX)
    }

    /// Runs a user command. Returns whether it changed anything.
    fn run(&mut self, command: Command, cx: &mut Context<'_, Self>) -> bool {
        let now = self.clock.now();
        let changed = match self.engine.command(command, now) {
            Ok(ops) => {
                self.after_ops(&ops);
                true
            }
            Err(OpError::NoChange) => false,
            Err(error) => {
                self.show(error.to_string(), true, cx);
                false
            }
        };
        self.pump(cx); // Start any fetch the command made due.
        changed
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

    /// Sidebar rows: the smart feeds, then each folder and, unless it is
    /// collapsed, its sources. The three folders always show.
    fn rebuild_sidebar(&mut self) {
        let library = self.engine.library();
        let mut rows = vec![
            SidebarRow::Heading("Smart Feeds"),
            SidebarRow::Filter(Filter::Today),
            SidebarRow::Filter(Filter::Unread),
            SidebarRow::Filter(Filter::Starred),
            SidebarRow::Heading("Feeds"),
        ];
        self.source_order.clear();
        for group in SourceGroup::ALL {
            let mut sources: Vec<_> =
                library.sources().filter(|source| source.kind.group() == group).collect();
            sources.sort_by_cached_key(|source| (source.title.to_lowercase(), source.id));
            self.source_order.extend(sources.iter().map(|source| source.id));
            rows.push(SidebarRow::Filter(Filter::Group(group)));
            if !self.collapsed.contains(&group) {
                rows.extend(
                    sources.iter().map(|source| SidebarRow::Filter(Filter::Source(source.id))),
                );
            }
        }
        assert_eq!(self.source_order.len(), library.source_count());
        self.sidebar = rows;
        if let Filter::Source(id) = self.filter
            && library.source(id).is_none()
        {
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

    pub fn set_filter(&mut self, filter: Filter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.pending_removal = None;
        self.entries.clear();
        self.refresh_entries();
        // The article pane shows only an article of this timeline.
        if self.selected_index().is_none() {
            self.selected = None;
            self.sync_article();
        }
        self.entry_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    pub fn select_filter(&mut self, filter: Filter, cx: &mut Context<'_, Self>) {
        self.set_filter(filter);
        cx.notify();
    }

    /// Shows an entry and marks it read.
    pub fn select_entry(&mut self, id: EntryId, cx: &mut Context<'_, Self>) {
        self.selected = Some(id);
        self.pending_removal = None;
        if let Some(index) = self.entries.iter().position(|listed| *listed == id) {
            self.entry_scroll.scroll_to_item(index, ScrollStrategy::Top);
        }
        let unread = self.engine.library().entry(id).is_some_and(|entry| !entry.read);
        if unread {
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

    fn is_unread(&self, id: EntryId) -> bool {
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
    /// else the first unread entry of the next source that has one.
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

    /// Opens the next source in sidebar order that has unread entries and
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
        let group = library.source(source).map(|source| source.kind.group());
        if let Some(group) = group
            && self.collapsed.remove(&group)
        {
            self.rebuild_sidebar();
        }
        self.set_filter(Filter::Source(source));
        if let Some(id) = self.entries.iter().copied().find(|id| self.is_unread(*id)) {
            self.select_entry(id, cx);
        }
        cx.notify();
        true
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

    pub fn toggle_read_selected(&mut self, cx: &mut Context<'_, Self>) {
        let Some(id) = self.selected else { return };
        let Some(read) = self.engine.library().entry(id).map(|entry| entry.read) else { return };
        self.run(Command::SetRead(id, !read), cx);
    }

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

    /// The folder of the selected sidebar row.
    fn selected_group(&self) -> Option<SourceGroup> {
        match self.filter {
            Filter::Group(group) => Some(group),
            Filter::Source(id) => {
                self.engine.library().source(id).map(|source| source.kind.group())
            }
            Filter::All | Filter::Unread | Filter::Starred | Filter::Today => None,
        }
    }

    pub fn set_collapsed(
        &mut self,
        group: SourceGroup,
        collapse: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if collapse {
            // A collapsing folder takes the selection of its hidden sources.
            if self.selected_group() == Some(group) {
                self.set_filter(Filter::Group(group));
            }
            self.collapsed.insert(group);
        } else {
            self.collapsed.remove(&group);
        }
        self.rebuild_sidebar();
        cx.notify();
    }

    pub fn toggle_folder(&mut self, group: SourceGroup, cx: &mut Context<'_, Self>) {
        let collapse = !self.collapsed.contains(&group);
        self.set_collapsed(group, collapse, cx);
    }

    fn set_all_collapsed(&mut self, collapse: bool, cx: &mut Context<'_, Self>) {
        for group in SourceGroup::ALL {
            self.set_collapsed(group, collapse, cx);
        }
    }

    pub fn refresh_all(&mut self, cx: &mut Context<'_, Self>) {
        self.run(Command::Refresh(None), cx);
        self.show("Refreshing all feeds…", false, cx);
    }

    fn remove_selected_source(&mut self, cx: &mut Context<'_, Self>) {
        let Filter::Source(id) = self.filter else {
            self.show("Select a feed in the sidebar to unsubscribe", true, cx);
            return;
        };
        let title =
            self.engine.library().source(id).map(|source| source.title.clone()).unwrap_or_default();
        if self.pending_removal != Some(id) {
            self.pending_removal = Some(id);
            self.show(format!("Press delete again to unsubscribe from {title}"), true, cx);
            return;
        }
        self.pending_removal = None;
        if self.run(Command::RemoveSource(id), cx) {
            self.show(format!("Unsubscribed from {title}"), false, cx);
        }
    }

    pub fn open_input(&mut self, cx: &mut Context<'_, Self>) {
        self.input = Some(InputField::default());
        self.status = None;
        cx.notify();
    }

    /// Submits the add-source field.
    fn submit_input(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = &mut self.input else { return };
        if field.busy {
            return;
        }
        match parse_input(&field.text) {
            Ok(SourceInput::Source(kind)) => {
                let title = kind.default_title();
                let existing = self.engine.library().find_source(&kind);
                if let Some(id) = existing {
                    self.input = None;
                    self.select_filter(Filter::Source(id), cx);
                    self.show(format!("Already following {title}"), false, cx);
                } else if self.run(Command::AddSource(kind.clone()), cx) {
                    self.input = None;
                    if let Some(id) = self.engine.library().find_source(&kind) {
                        self.select_filter(Filter::Source(id), cx);
                    }
                    self.show(format!("Following {title}"), false, cx);
                }
            }
            Ok(SourceInput::Opml { path }) => {
                field.busy = true;
                field.error = None;
                Self::import_opml(expand_home(&path), cx);
            }
            Err(error) => field.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// Reads and parses an OPML file off the UI thread, then subscribes.
    fn import_opml(path: PathBuf, cx: &mut Context<'_, Self>) {
        let read = cx.background_executor().spawn(async move {
            let bytes =
                std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            opml::parse(&bytes).map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |reader, cx| reader.finish_import(result, cx)).ok();
        })
        .detach();
    }

    fn finish_import(
        &mut self,
        result: Result<opml::OpmlImport, String>,
        cx: &mut Context<'_, Self>,
    ) {
        let import = match result {
            Ok(import) => import,
            Err(error) => {
                if let Some(field) = &mut self.input {
                    field.busy = false;
                    field.error = Some(error);
                }
                cx.notify();
                return;
            }
        };
        let before = self.engine.library().source_count();
        self.run(Command::Import(import.sources), cx);
        let added = self.engine.library().source_count() - before;
        self.input = None;
        let skipped = if import.skipped > 0 {
            format!(", skipped {}", import.skipped)
        } else {
            String::new()
        };
        self.show(format!("Imported {added} new feeds{skipped}"), false, cx);
        cx.notify();
    }

    /// Typing into the add-source field. Only active while it is open.
    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(field) = &mut self.input else { return };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let command = modifiers.control || modifiers.platform || modifiers.alt;
        match keystroke.key.as_str() {
            "escape" => self.input = None,
            "enter" => self.submit_input(cx),
            "backspace" if command => field.text.clear(),
            "backspace" => {
                field.text.pop();
            }
            "v" if command => {
                let pasted =
                    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                push_bounded(&mut field.text, pasted.trim());
            }
            _ if command => return,
            _ => {
                let Some(typed) = keystroke.key_char.as_deref() else { return };
                push_bounded(&mut field.text, typed);
                field.error = None;
            }
        }
        cx.stop_propagation();
        cx.notify();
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
                if let Some(group) = this.selected_group() {
                    this.set_collapsed(group, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExpandFolder, _, cx| {
                if let Some(group) = this.selected_group() {
                    this.set_collapsed(group, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CollapseAll, _, cx| this.set_all_collapsed(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAll, _, cx| this.set_all_collapsed(false, cx)))
            .on_action(cx.listener(|this, _: &RefreshAll, _, cx| this.refresh_all(cx)))
            .on_action(cx.listener(|this, _: &AddSource, _, cx| this.open_input(cx)))
            .on_action(cx.listener(|this, _: &RemoveSource, _, cx| {
                this.remove_selected_source(cx);
                cx.notify();
            }))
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
        if self.input.is_some() { INPUT_CONTEXT } else { READER_CONTEXT }
    }
}

fn push_bounded(text: &mut String, addition: &str) {
    let room = INPUT_BYTES_MAX.saturating_sub(text.len());
    text.push_str(truncated(addition, room));
    assert!(text.len() <= INPUT_BYTES_MAX);
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}
