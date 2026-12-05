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

use buffer_core::article::Article;
use buffer_core::engine::{Command, Engine};
use buffer_core::library::{EntryId, Op, OpError, SourceId, View as Filter};
use buffer_core::limits::INPUT_BYTES_MAX;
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
        PageDown,
        PageUp,
        ScrollDown,
        ScrollUp,
        OpenInBrowser,
        OpenComments,
        ToggleRead,
        ToggleStar,
        MarkAllRead,
        Refresh,
        RefreshAll,
        AddSource,
        RemoveSource,
        ShowAll,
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

/// The keymap. Reader keys only apply when no text field is open.
pub fn bind_keys(cx: &mut App) {
    let reader = Some(READER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("j", NextEntry, reader),
        KeyBinding::new("down", NextEntry, reader),
        KeyBinding::new("k", PrevEntry, reader),
        KeyBinding::new("up", PrevEntry, reader),
        KeyBinding::new("shift-j", NextSource, reader),
        KeyBinding::new("]", NextSource, reader),
        KeyBinding::new("shift-k", PrevSource, reader),
        KeyBinding::new("[", PrevSource, reader),
        KeyBinding::new("space", PageDown, reader),
        KeyBinding::new("shift-space", PageUp, reader),
        KeyBinding::new("ctrl-e", ScrollDown, reader),
        KeyBinding::new("ctrl-y", ScrollUp, reader),
        KeyBinding::new("o", OpenInBrowser, reader),
        KeyBinding::new("enter", OpenInBrowser, reader),
        KeyBinding::new("c", OpenComments, reader),
        KeyBinding::new("m", ToggleRead, reader),
        KeyBinding::new("s", ToggleStar, reader),
        KeyBinding::new("shift-a", MarkAllRead, reader),
        KeyBinding::new("r", Refresh, reader),
        KeyBinding::new("shift-r", RefreshAll, reader),
        KeyBinding::new("a", AddSource, reader),
        KeyBinding::new("shift-x", RemoveSource, reader),
        KeyBinding::new("1", ShowAll, reader),
        KeyBinding::new("2", ShowUnread, reader),
        KeyBinding::new("3", ShowStarred, reader),
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
}

/// One row of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarRow {
    /// A selectable view: a smart view or one source.
    Filter(Filter),
    /// A section heading.
    Header(SourceGroup),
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
    pub filter: Filter,
    /// The entries listed, newest first.
    pub entries: Vec<EntryId>,
    pub selected: Option<EntryId>,
    pub entry_scroll: UniformListScrollHandle,
    /// The reading pane: item 0 is the header, then one item per block.
    pub article: ListState,
    /// The article the reading pane was laid out for.
    article_shown: Option<Arc<Article>>,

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
            filter: Filter::All,
            entries: Vec::new(),
            selected: None,
            entry_scroll: UniformListScrollHandle::new(),
            article: ListState::new(0, ListAlignment::Top, px(1000.0)),
            article_shown: None,
            input: None,
            status: None,
            status_timer: Task::ready(()),
            pending_removal: None,
            pump_task: Task::ready(()),
            _subscriptions: vec![appearance, quit],
        };
        reader.rebuild_sidebar();
        reader.refresh_entries();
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
            !matches!(op, Op::SetRead { .. } | Op::SetStarred { .. } | Op::MarkAllRead { .. })
        });
        if changes_listing {
            self.rebuild_sidebar();
            self.refresh_entries();
        }
        self.sync_article();
    }

    /// Sidebar rows: smart views, then each non-empty group of sources.
    fn rebuild_sidebar(&mut self) {
        let library = self.engine.library();
        let mut rows = vec![
            SidebarRow::Filter(Filter::All),
            SidebarRow::Filter(Filter::Unread),
            SidebarRow::Filter(Filter::Starred),
        ];
        for group in SourceGroup::ALL {
            let mut sources: Vec<_> =
                library.sources().filter(|source| source.kind.group() == group).collect();
            if sources.is_empty() {
                continue;
            }
            sources.sort_by_cached_key(|source| (source.title.to_lowercase(), source.id));
            rows.push(SidebarRow::Header(group));
            rows.extend(sources.iter().map(|source| SidebarRow::Filter(Filter::Source(source.id))));
        }
        self.sidebar = rows;
        if let Filter::Source(id) = self.filter
            && library.source(id).is_none()
        {
            self.set_filter(Filter::All);
        }
    }

    /// Re-lists entries for the current filter, keeping the selection.
    fn refresh_entries(&mut self) {
        let library = self.engine.library();
        let mut entries = library.entries_in(self.filter);
        if self.filter == Filter::Unread {
            // Entries read during this visit stay listed until the view changes,
            // so the list does not jump under the reader.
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
        self.entries = entries;
        if self.selected.is_some_and(|id| library.entry(id).is_none()) {
            self.selected = None;
        }
    }

    /// Lays the reading pane out again if the shown article changed.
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
        let blocks = self.article_shown.as_ref().map_or(0, |article| article.blocks.len());
        let items = if self.article_shown.is_some() { 1 + blocks } else { 0 };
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

    fn move_entry(&mut self, step: isize, cx: &mut Context<'_, Self>) {
        if self.entries.is_empty() {
            return;
        }
        let current =
            self.selected.and_then(|id| self.entries.iter().position(|listed| *listed == id));
        let last = self.entries.len() - 1;
        let next = match current {
            None => 0,
            Some(index) => index.saturating_add_signed(step).min(last),
        };
        if let Some(&id) = self.entries.get(next) {
            self.select_entry(id, cx);
        }
    }

    fn move_filter(&mut self, step: isize, cx: &mut Context<'_, Self>) {
        let filters: Vec<Filter> = self
            .sidebar
            .iter()
            .filter_map(|row| match row {
                SidebarRow::Filter(filter) => Some(*filter),
                SidebarRow::Header(_) => None,
            })
            .collect();
        let current = filters.iter().position(|filter| *filter == self.filter).unwrap_or(0);
        let next = current.saturating_add_signed(step).min(filters.len().saturating_sub(1));
        if let Some(&filter) = filters.get(next) {
            self.select_filter(filter, cx);
        }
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
        match self.selected_url(comments) {
            Some(url) => cx.open_url(&url),
            None => self.show("This entry has no link", true, cx),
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

    fn scope(&self) -> Option<SourceId> {
        match self.filter {
            Filter::Source(id) => Some(id),
            Filter::All | Filter::Unread | Filter::Starred => None,
        }
    }

    fn refresh(&mut self, everything: bool, cx: &mut Context<'_, Self>) {
        let scope = if everything { None } else { self.scope() };
        self.run(Command::Refresh(scope), cx);
        let label = scope
            .and_then(|id| self.engine.library().source(id))
            .map_or_else(|| "all sources".to_owned(), |source| source.title.clone());
        self.show(format!("Refreshing {label}…"), false, cx);
    }

    fn remove_selected_source(&mut self, cx: &mut Context<'_, Self>) {
        let Some(id) = self.scope() else {
            self.show("Select a source in the sidebar to remove it", true, cx);
            return;
        };
        let title =
            self.engine.library().source(id).map(|source| source.title.clone()).unwrap_or_default();
        if self.pending_removal != Some(id) {
            self.pending_removal = Some(id);
            self.show(format!("Press shift-x again to unsubscribe from {title}"), true, cx);
            return;
        }
        self.pending_removal = None;
        if self.run(Command::RemoveSource(id), cx) {
            self.show(format!("Unsubscribed from {title}"), false, cx);
        }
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
        self.show(format!("Imported {added} new sources{skipped}"), false, cx);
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
            .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                this.scroll_article(this.page_height());
                cx.notify();
            }))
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
            .on_action(cx.listener(|this, _: &OpenInBrowser, _, cx| this.open_selected(false, cx)))
            .on_action(cx.listener(|this, _: &OpenComments, _, cx| this.open_selected(true, cx)))
            .on_action(cx.listener(|this, _: &ToggleRead, _, cx| this.toggle_read_selected(cx)))
            .on_action(cx.listener(|this, _: &ToggleStar, _, cx| this.toggle_star_selected(cx)))
            .on_action(cx.listener(|this, _: &MarkAllRead, _, cx| {
                let scope = this.scope();
                this.run(Command::MarkAllRead(scope), cx);
            }))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.refresh(false, cx)))
            .on_action(cx.listener(|this, _: &RefreshAll, _, cx| this.refresh(true, cx)))
            .on_action(cx.listener(|this, _: &AddSource, _, cx| {
                this.input = Some(InputField::default());
                this.status = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &RemoveSource, _, cx| {
                this.remove_selected_source(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowAll, _, cx| this.select_filter(Filter::All, cx)))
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
