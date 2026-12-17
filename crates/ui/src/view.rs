//! Rendering the reader in `NetNewsWire`'s three-pane layout: the sidebar of
//! smart feeds and folders, the timeline, and the article.

use std::time::Instant;

use buffer_library::{Entry, EntryId, FolderId, Source, View as Filter};
use buffer_model::{Block, Clock as _, ENTRIES_MAX, ListMarker, SourceKind, Timestamp};
use gpui::{
    AnyElement, ClickEvent, Context, Font, FontWeight, Hsla, ImageSource, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Render, SharedString, Stateful, Styled, TextRun, Window,
    div, font, img, list, point, prelude::*, px, retain_all, svg, uniform_list,
};

use crate::{
    ARTICLE_TAIL, Controls, DraggedFeed, Elevation, Glass, MONO, MenuTarget, Reader, RichTextView,
    SANS, Shape, SidebarRow, Theme,
};

/// The sidebar column, including the inset around its floating panel.
const SIDEBAR_WIDTH: f32 = 236.0 + 2.0 * Shape::SIDEBAR_INSET;
/// The timeline's width when the window has room for it.
const TIMELINE_WIDTH: f32 = 380.0;
/// Narrow windows shrink the timeline, never below `TIMELINE_WIDTH_MIN`,
/// so the article keeps `ARTICLE_WIDTH_MIN` for as long as it can.
const TIMELINE_WIDTH_MIN: f32 = 300.0;
const ARTICLE_WIDTH_MIN: f32 = 400.0;
/// The floating toolbars' band; content scrolls underneath it.
const TOOLBAR_HEIGHT: f32 = 52.0;
/// The sidebar's controls share the toolbar row's centre line, as in
/// `NetNewsWire` 7: their band starts below the panel's inset and rim, so it
/// is shorter by both, top and bottom.
const SIDEBAR_CONTROLS_HEIGHT: f32 = TOOLBAR_HEIGHT - 2.0 * (Shape::SIDEBAR_INSET + 1.0);
/// The fade under a floating toolbar reaches a little below it.
const TOOLBAR_FADE: f32 = TOOLBAR_HEIGHT + 14.0;
const TOOL_SIZE: f32 = 30.0;
const SIDEBAR_ROW_HEIGHT: f32 = 30.0;
const READING_WIDTH: f32 = 680.0;

/// Timeline rows: `NetNewsWire`'s cell, at a fixed height so the list
/// virtualises. Title and summary share three lines.
const ROW_HEIGHT: f32 = 92.0;
const ROW_TEXT_LINES: usize = 3;
const ROW_TITLE_LINES_MAX: usize = 2;
const ROW_FONT_SIZE: f32 = 13.0;
const ROW_LINE_HEIGHT: f32 = 17.0;
const ROW_ICON: f32 = 32.0;
/// The unread dot's column, left of the icon.
const ROW_DOT_COLUMN: f32 = 22.0;
/// The gap between a timeline row's rounded cell and the pane's edges.
const ROW_INSET: f32 = 8.0;
const ROW_PADDING_RIGHT: f32 = 14.0;
const ROW_ICON_GAP: f32 = 10.0;

/// A click handler for a toolbar button.
pub type Listener = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let started = Instant::now();
        let theme = self.theme;
        let root = div()
            .key_context(self.key_context())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(theme.chrome)
            .text_color(theme.title)
            .font_family(SANS)
            .text_size(px(13.0));
        Self::bind_actions(root, cx)
            .child(self.render_sidebar(cx))
            .child(self.render_timeline(window, cx))
            .child(self.render_detail(cx))
            .children(self.status.is_some().then(|| self.render_status(cx)))
            .children(self.sheet.is_some().then(|| self.render_sheet(cx)))
            .children(self.menu.is_some().then(|| self.render_menu(cx)))
            .child(self.frames.end_of_frame(started))
    }
}

impl Render for DraggedFeed {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        Glass::surface(&theme, theme.glass, Elevation::Menu)
            .px_3()
            .py_1()
            .rounded(px(Shape::ITEM_RADIUS))
            .font_family(SANS)
            .text_size(px(13.0))
            .text_color(theme.sidebar_text)
            .child(self.name.clone())
    }
}

impl Reader {
    /// Scrolls timeline row `index` to just under the floating header,
    /// unless it is already fully in view. GPUI's `scroll_to_item` misplaces
    /// rows in a list with padding, so the offset is set directly.
    pub fn reveal_row(&self, index: usize) {
        assert!(index < ENTRIES_MAX);
        let state = self.entry_scroll.0.borrow();
        let handle = &state.base_handle;
        let row_top = ROW_HEIGHT * f32::from(u16::try_from(index).unwrap_or(u16::MAX));
        let offset = -f32::from(handle.offset().y);
        let visible = f32::from(handle.bounds().size.height) - TOOLBAR_FADE - ROW_INSET;
        let in_view = row_top >= offset && row_top + ROW_HEIGHT <= offset + visible;
        if index == 0 || !in_view {
            handle.set_offset(point(px(0.0), px(-row_top)));
        }
    }

    /// The article pane with nothing selected: `NetNewsWire`'s "No
    /// Selection", or, with no subscriptions yet, a welcome with the two
    /// ways to start.
    fn render_empty_detail(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let pane = div().flex_1().flex().flex_col().items_center().justify_center();
        if self.engine.library().source_count() > 0 {
            return pane
                .text_size(px(15.0))
                .text_color(theme.secondary)
                .child("No Selection")
                .into_any_element();
        }
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.open_add_feed(cx));
        let import = cx.listener(|_, _: &ClickEvent, _, cx| Self::import_opml(cx));
        pane.gap_3()
            .child(
                div().text_size(px(22.0)).font_weight(FontWeight::BOLD).child("Welcome to Buffer"),
            )
            .child(
                div()
                    .max_w(px(380.0))
                    .text_center()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(theme.secondary)
                    .child(
                        "Subscribe to the sites you read. Add a feed by its web address or a \
                         Substack name, or bring your subscriptions from another reader.",
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_3()
                    .child(
                        Controls::button(&theme, "welcome-import", "Import Subscriptions…", false)
                            .on_click(import),
                    )
                    .child(
                        Controls::button(&theme, "welcome-add", "Add Feed…", true).on_click(add),
                    ),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(px(12.0))
                    .text_color(theme.secondary)
                    .child("Ctrl-N adds a feed at any time."),
            )
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let rows: Vec<AnyElement> = self
            .sidebar
            .iter()
            .enumerate()
            .map(|(index, row)| self.render_sidebar_row(index, *row, cx))
            .collect();
        let refresh = cx.listener(|this, _: &ClickEvent, _, cx| this.refresh_all(cx));
        let add = cx.listener(|this, event: &ClickEvent, _, cx| {
            this.open_menu(MenuTarget::AddButton, event.position(), cx);
        });
        let has_feeds = self.engine.library().source_count() > 0;
        let panel = Glass::surface(&theme, theme.sidebar, Elevation::Resting)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(Shape::SIDEBAR_RADIUS));
        let panel = panel
            .child(
                div()
                    .h(px(SIDEBAR_CONTROLS_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px_3()
                    .justify_end()
                    .gap_1()
                    .when(has_feeds, |bar| {
                        bar.child(Self::tool(
                            &theme,
                            "refresh",
                            "refresh.svg",
                            theme.icon,
                            Box::new(refresh),
                        ))
                    })
                    .child(Self::tool(&theme, "add", "plus.svg", theme.icon, Box::new(add))),
            )
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_3()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            this.open_menu(MenuTarget::SidebarSpace, event.position, cx);
                        }),
                    )
                    .children(rows),
            )
            .children(self.fetch_summary().map(|summary| {
                div()
                    .px_4()
                    .py_2()
                    .text_size(px(11.0))
                    .text_color(theme.sidebar_dim)
                    .one_line()
                    .child(summary)
            }));
        div().w(px(SIDEBAR_WIDTH)).flex_none().h_full().p(px(Shape::SIDEBAR_INSET)).child(panel)
    }

    /// `NetNewsWire` shows progress at the foot of the sidebar only while
    /// it refreshes.
    fn fetch_summary(&self) -> Option<String> {
        match self.engine.fetches_inflight() {
            0 => None,
            1 => Some("Refreshing 1 feed…".to_owned()),
            inflight => Some(format!("Refreshing {inflight} feeds…")),
        }
    }

    fn render_sidebar_row(
        &self,
        index: usize,
        row: SidebarRow,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let filter = match row {
            SidebarRow::Heading(label) => {
                let heading = div()
                    .id(("heading", index))
                    .px_2()
                    .pt(px(14.0))
                    .pb(px(4.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.sidebar_dim)
                    .child(label);
                // The Feeds heading takes feeds dropped out of their folder.
                return if label == "Feeds" {
                    heading
                        .rounded(px(Shape::ITEM_RADIUS))
                        .drag_over::<DraggedFeed>(move |style, _, _, _| style.bg(theme.hover))
                        .on_drop(cx.listener(|this, feed: &DraggedFeed, _, cx| {
                            this.move_feed(feed.id, None, cx);
                        }))
                        .into_any_element()
                } else {
                    heading.into_any_element()
                };
            }
            SidebarRow::Filter(filter) => filter,
        };
        let library = self.engine.library();
        let source = match filter {
            Filter::Source(id) => library.source(id),
            _ => None,
        };
        let (label, unread) = match filter {
            Filter::Today => ("Today".to_owned(), self.counts.today),
            Filter::All | Filter::Unread => ("All Unread".to_owned(), library.unread_total()),
            Filter::Starred => ("Starred".to_owned(), self.counts.starred),
            Filter::Folder(id) => (
                library.folder(id).map(|folder| folder.name.clone()).unwrap_or_default(),
                library.unread_in(filter, Timestamp::ZERO),
            ),
            Filter::Source(_) => {
                source.map_or((String::new(), 0), |s| (s.name().to_owned(), s.unread))
            }
        };
        let selected = self.filter == filter;
        let disclosure = match filter {
            Filter::Folder(id) => Some(self.render_disclosure(id, cx)),
            _ => None,
        };
        let in_folder = source.is_some_and(|source| source.folder.is_some());
        let indent = match filter {
            Filter::Folder(_) => px(0.0),
            Filter::Source(_) if in_folder => px(34.0),
            _ => px(20.0),
        };
        let trailing = source.map_or(Trailing::Count(unread), |source| self.trailing(source));
        let mut row = div()
            .id(("sidebar-row", index))
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(SIDEBAR_ROW_HEIGHT))
            .pl(indent)
            .pr(px(10.0))
            .rounded(px(Shape::ITEM_RADIUS))
            .cursor_pointer()
            .text_color(theme.sidebar_text)
            .when(selected, |row| row.bg(theme.sidebar_selected))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.standard_click() {
                    this.select_filter(filter, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.select_filter(filter, cx);
                    this.open_menu(MenuTarget::Sidebar(filter), event.position, cx);
                }),
            );
        match filter {
            Filter::Folder(folder) => {
                row = row
                    .drag_over::<DraggedFeed>(move |style, _, _, _| style.bg(theme.hover))
                    .on_drop(cx.listener(move |this, feed: &DraggedFeed, _, cx| {
                        this.move_feed(feed.id, Some(folder), cx);
                    }));
            }
            Filter::Source(id) => {
                let dragged = DraggedFeed { id, name: label.clone(), theme };
                row = row.on_drag(dragged, |feed, _, _, cx| cx.new(|_| feed.clone()));
            }
            Filter::All | Filter::Unread | Filter::Starred | Filter::Today => {}
        }
        row.children(disclosure)
            .child(self.sidebar_icon(filter, source))
            .child(div().flex_1().min_w_0().one_line().child(label))
            .child(trailing.render(&theme))
            .into_any_element()
    }

    fn render_disclosure(&self, folder: FolderId, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let collapsed = self.collapsed.contains(&folder);
        let icon = if collapsed { "chevron-right.svg" } else { "chevron-down.svg" };
        div()
            .id(("disclosure", folder.0 as usize))
            .size(px(14.0))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_folder(folder, cx);
            }))
            .child(Self::icon_svg(icon, 11.0, theme.sidebar_dim))
            .into_any_element()
    }

    fn sidebar_icon(&self, filter: Filter, source: Option<&Source>) -> AnyElement {
        let theme = self.theme;
        match filter {
            Filter::Today => Self::icon_svg("sun.svg", 16.0, theme.icon_today),
            Filter::All | Filter::Unread => {
                Self::icon_svg("all-unread.svg", 16.0, theme.icon_folder)
            }
            Filter::Starred => Self::icon_svg("star-fill.svg", 16.0, theme.icon_star),
            Filter::Folder(_) => Self::icon_svg("folder.svg", 16.0, theme.icon_folder),
            Filter::Source(_) => match source {
                Some(source) => Self::favicon(source, 16.0, &theme),
                None => div().into_any_element(),
            },
        }
    }

    fn trailing(&self, source: &Source) -> Trailing {
        let failed_last = source
            .last_failure
            .as_ref()
            .is_some_and(|failure| source.last_success.is_none_or(|success| failure.at > success));
        if self.engine.is_fetching(source.id) {
            Trailing::Busy
        } else if failed_last {
            Trailing::Failed
        } else {
            Trailing::Count(source.unread)
        }
    }

    fn render_timeline(&self, window: &Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let unread = self.engine.library().unread_in(self.filter, self.clock.now());
        let unread = match self.filter {
            Filter::Today => self.counts.today,
            Filter::Starred => self.counts.starred,
            _ => unread,
        };
        let mark_all = cx.listener(|this, _: &ClickEvent, _, cx| this.mark_all_read(cx));
        let body = if self.entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.secondary)
                .child(self.empty_timeline_message())
                .into_any_element()
        } else {
            uniform_list(
                "timeline",
                self.entries.len(),
                cx.processor(|this, range: core::ops::Range<usize>, window, cx| {
                    range.map(|index| this.render_row(index, window, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.entry_scroll.clone())
            // GPUI 0.2's uniform list offsets its items by twice the top and
            // bottom padding, so half of each starts the first row below the
            // header's fade.
            .pt(px(TOOLBAR_FADE / 2.0))
            .pb(px(ROW_INSET / 2.0))
            .flex_1()
            .into_any_element()
        };
        // The list fills the pane and scrolls under the floating header.
        div()
            .relative()
            .w(px(Self::timeline_width(window)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.pane)
            .border_r_1()
            .border_color(theme.divider)
            .child(body)
            .child(Glass::fade(&theme, TOOLBAR_FADE))
            .child(
                Self::floating_toolbar()
                    .pl(px(ROW_INSET + ROW_DOT_COLUMN))
                    .pr(px(ROW_INSET + 4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .one_line()
                                    .child(self.filter_title()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.secondary)
                                    .child(format!("{unread} unread")),
                            ),
                    )
                    .child(Glass::capsule(&theme).child(Self::tool(
                        &theme,
                        "mark-all-read",
                        "mark-all-read.svg",
                        theme.icon,
                        Box::new(mark_all),
                    ))),
            )
    }

    fn filter_title(&self) -> String {
        match self.filter {
            Filter::Today => "Today".to_owned(),
            Filter::All | Filter::Unread => "All Unread".to_owned(),
            Filter::Starred => "Starred".to_owned(),
            Filter::Folder(id) => self
                .engine
                .library()
                .folder(id)
                .map(|folder| folder.name.clone())
                .unwrap_or_default(),
            Filter::Source(id) => self
                .engine
                .library()
                .source(id)
                .map(|source| source.name().to_owned())
                .unwrap_or_default(),
        }
    }

    fn empty_timeline_message(&self) -> String {
        let library = self.engine.library();
        if library.source_count() == 0 {
            return "No feeds yet".to_owned();
        }
        match self.filter {
            _ if self.engine.fetches_inflight() > 0 && library.entry_count() == 0 => {
                "Fetching your feeds…".to_owned()
            }
            Filter::Today => "Nothing new today".to_owned(),
            Filter::All | Filter::Unread => "All caught up".to_owned(),
            Filter::Starred => "No starred articles".to_owned(),
            Filter::Folder(_) => "No articles".to_owned(),
            Filter::Source(id) => match library.source(id) {
                Some(source) if self.engine.is_fetching(id) => {
                    format!("Fetching {}…", source.name())
                }
                Some(Source { last_failure: Some(failure), .. }) => failure.message.clone(),
                _ => "No articles yet".to_owned(),
            },
        }
    }

    /// One timeline cell: unread dot, feed icon, title and summary sharing
    /// three lines, and the feed name and date underneath.
    fn render_row(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let row =
            div().id(("entry", index)).h(px(ROW_HEIGHT)).w_full().px(px(ROW_INSET)).py(px(2.0));
        let library = self.engine.library();
        let Some(entry) = self.entries.get(index).and_then(|id| library.entry(*id)) else {
            return row;
        };
        let source = library.source(entry.source);
        let id = entry.id;
        let selected = self.selected == Some(id);
        let (text, dim) = if selected {
            (theme.on_selection, theme.on_selection_dim)
        } else {
            (theme.title, theme.secondary)
        };
        let (title, title_lines) =
            Self::clamp_lines(&entry.title, FontWeight::SEMIBOLD, ROW_TITLE_LINES_MAX, window);
        let summary_lines = ROW_TEXT_LINES - title_lines;
        let summary = Self::row_summary(entry);
        let summary = if summary.is_empty() {
            summary
        } else {
            Self::clamp_lines(&summary, FontWeight::NORMAL, summary_lines, window).0
        };
        let feed = source.map(|source| source.name().to_owned()).unwrap_or_default();
        let feed = match &entry.hn {
            Some(hn) => format!("{feed} · {} points", hn.points.unwrap_or(0)),
            None => feed,
        };
        let cell = div()
            .size_full()
            .flex()
            .rounded(px(Shape::ROW_RADIUS))
            .pt(px(6.0))
            .pb(px(8.0))
            .pr(px(ROW_PADDING_RIGHT))
            .cursor_pointer()
            .when(selected, |cell| cell.bg(theme.selection))
            .child(
                div().w(px(ROW_DOT_COLUMN)).flex_none().flex().justify_center().pt(px(5.0)).child(
                    div().size(px(8.0)).rounded_full().when(!entry.read, |dot| {
                        dot.bg(if selected { theme.on_selection } else { theme.unread_dot })
                    }),
                ),
            )
            .child(div().flex_none().pt(px(2.0)).child(match source {
                Some(source) => Self::favicon(source, ROW_ICON, &theme),
                None => div().size(px(ROW_ICON)).into_any_element(),
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(ROW_ICON_GAP))
                    .flex()
                    .flex_col()
                    .text_size(px(ROW_FONT_SIZE))
                    .line_height(px(ROW_LINE_HEIGHT))
                    .child(
                        div()
                            .w_full()
                            .max_h(px(ROW_LINE_HEIGHT * 3.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .w_full()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(text)
                                    .child(title),
                            )
                            .when(summary_lines > 0 && !summary.is_empty(), |text| {
                                text.child(
                                    div().text_color(dim).clamped(summary_lines).child(summary),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(ROW_FONT_SIZE * 0.9))
                            .font_weight(FontWeight::BOLD)
                            .text_color(dim)
                            .child(div().flex_1().min_w_0().one_line().child(feed))
                            .child(
                                div()
                                    .flex_none()
                                    .child(Self::timeline_date(entry.published, self.clock.now())),
                            ),
                    ),
            )
            .when(entry.starred, |cell| {
                cell.child(div().flex_none().pt(px(2.0)).child(Self::icon_svg(
                    "star-fill.svg",
                    11.0,
                    if selected { theme.on_selection } else { theme.icon_star },
                )))
            });
        Self::row_interaction(row, id, cx).child(cell)
    }

    /// Click selects a timeline row; right-click opens its menu.
    fn row_interaction(
        row: Stateful<gpui::Div>,
        id: EntryId,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<gpui::Div> {
        row.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            if event.standard_click() {
                this.select_entry(id, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_menu(MenuTarget::Entry(id), event.position, cx);
            }),
        )
    }

    fn render_detail(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let entry = self.selected.and_then(|id| self.engine.library().entry(id));
        let pane = div().relative().flex_1().min_w_0().h_full().flex().flex_col().bg(theme.pane);
        let content = match entry {
            None => self.render_empty_detail(cx),
            // One image cache per article: switching articles drops the
            // last article's decoded images.
            Some(entry) => div()
                .flex_1()
                .min_h_0()
                .image_cache(retain_all(("article", entry.id.0)))
                .child(
                    list(
                        self.article.clone(),
                        cx.processor(|this, index: usize, _window, cx| {
                            this.render_article_item(index, cx)
                        }),
                    )
                    .pt(px(TOOLBAR_HEIGHT))
                    .size_full(),
                )
                .into_any_element(),
        };
        pane.child(content)
            .when(entry.is_some(), |pane| pane.child(Glass::fade(&theme, TOOLBAR_FADE)))
            .child(self.render_detail_toolbar(entry, cx))
    }

    fn render_detail_toolbar(
        &self,
        entry: Option<&Entry>,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let has_entry = entry.is_some();
        let read_icon =
            if entry.is_some_and(|entry| entry.read) { "circle.svg" } else { "circle-fill.svg" };
        let starred = entry.is_some_and(|entry| entry.starred);
        let (star_icon, star_color) =
            if starred { ("star-fill.svg", theme.icon_star) } else { ("star.svg", theme.icon) };
        let enabled = |color: Hsla| if has_entry { color } else { color.opacity(0.35) };
        let has_comments = entry.is_some_and(|entry| entry.hn.is_some());
        let toggle_read = cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_read_selected(cx));
        let star = cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_star_selected(cx));
        let next = cx.listener(|this, _: &ClickEvent, _, cx| this.next_unread(cx));
        let comments = cx.listener(|this, _: &ClickEvent, _, cx| this.open_selected(true, cx));
        let open = cx.listener(|this, _: &ClickEvent, _, cx| this.open_selected(false, cx));
        // `NetNewsWire` groups the article commands in one capsule at the
        // pane's leading edge.
        Self::floating_toolbar().px(px(12.0)).child(
            Glass::capsule(&theme)
                .child(Self::tool(
                    &theme,
                    "toggle-read",
                    read_icon,
                    enabled(theme.icon),
                    Box::new(toggle_read),
                ))
                .child(Self::tool(&theme, "star", star_icon, enabled(star_color), Box::new(star)))
                .child(Self::tool(
                    &theme,
                    "next-unread",
                    "next-unread.svg",
                    theme.icon,
                    Box::new(next),
                ))
                .when(has_comments, |bar| {
                    bar.child(Self::tool(
                        &theme,
                        "comments",
                        "comments.svg",
                        theme.icon,
                        Box::new(comments),
                    ))
                })
                .child(Self::tool(
                    &theme,
                    "open",
                    "compass.svg",
                    enabled(theme.icon),
                    Box::new(open),
                )),
        )
    }

    fn render_article_item(&self, index: usize, cx: &mut Context<'_, Self>) -> AnyElement {
        let Some(entry) = self.selected.and_then(|id| self.engine.library().entry(id)) else {
            return div().into_any_element();
        };
        let content = if index == 0 {
            self.render_article_header(entry, cx).into_any_element()
        } else {
            let block = index - 1;
            match entry.article.blocks.get(block) {
                Some(Block::Image { alt, url }) if self.inline_images.contains(&block) => {
                    Self::render_image(block, alt, url, &self.theme)
                }
                Some(other) => Self::render_block(block, other, &self.theme),
                None => div().into_any_element(),
            }
        };
        let is_last = index == entry.article.blocks.len();
        div()
            .w_full()
            .flex()
            .justify_center()
            .px_10()
            .when(is_last, |item| item.pb(px(ARTICLE_TAIL)))
            .child(div().w_full().max_w(px(READING_WIDTH)).child(content))
            .into_any_element()
    }

    /// `NetNewsWire`'s header: feed and author with the feed icon, a rule,
    /// the title, and the dateline.
    fn render_article_header(&self, entry: &Entry, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let source = self.engine.library().source(entry.source);
        let feed = source.map(|source| source.name().to_owned()).unwrap_or_default();
        let mut dateline = Self::full_date(entry.published);
        if let Some(hn) = &entry.hn {
            let points = Self::plural(hn.points.unwrap_or(0), "point");
            let comments = Self::plural(hn.comments.unwrap_or(0), "comment");
            dateline = format!("{dateline} · {points} · {comments}");
        }
        let link_post = entry.article.blocks.is_empty();
        let url = entry.url.clone();
        div()
            .pt(px(36.0))
            .pb(px(20.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .pb_3()
                    .border_b_1()
                    .border_color(theme.rule)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(15.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.article_feed)
                                    .one_line()
                                    .child(feed),
                            )
                            .children(entry.author.clone().map(|author| {
                                div().text_color(theme.article_title).one_line().child(author)
                            })),
                    )
                    .children(source.map(|source| Self::favicon(source, 48.0, &theme))),
            )
            .child(
                div()
                    .id("article-title")
                    .mt(px(20.0))
                    .text_size(px(26.0))
                    .line_height(px(32.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.article_title)
                    .when_some(url, |title, url| {
                        title.cursor_pointer().on_click(move |_, _, cx| cx.open_url(&url))
                    })
                    .child(entry.title.clone()),
            )
            .child(
                div()
                    .mt_2()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.dateline)
                    .child(dateline.to_uppercase()),
            )
            .when(link_post, |header| {
                let hint = if entry.hn.is_some() {
                    "A link post. Press B for the article or C for the discussion."
                } else {
                    "No text in the feed. Press B to read it on the web."
                };
                header.child(
                    div()
                        .id("link-post")
                        .mt_6()
                        .text_size(px(16.0))
                        .text_color(theme.dateline)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.open_selected(false, cx)))
                        .child(hint),
                )
            })
    }

    fn render_status(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let status = self
            .status
            .clone()
            .unwrap_or_else(|| crate::Status { message: String::new(), is_error: false });
        let color = if status.is_error { theme.danger } else { theme.title };
        div().absolute().bottom_5().left_0().right_0().flex().justify_center().child(
            div()
                .id("status")
                .px_5()
                .py_2()
                .rounded_full()
                .bg(theme.glass)
                .border_1()
                .border_color(theme.rim)
                .text_color(color)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.status = None;
                    cx.notify();
                }))
                .child(status.message),
        )
    }
}

/// What the right edge of a feed row shows.
pub enum Trailing {
    /// An unread count; nothing when zero.
    Count(u32),
    /// A fetch is in flight.
    Busy,
    /// The last fetch failed.
    Failed,
}

impl Trailing {
    fn render(&self, theme: &Theme) -> AnyElement {
        let label = div().text_size(px(12.0)).flex_none().text_color(theme.sidebar_dim);
        match self {
            Self::Count(0) => div().into_any_element(),
            Self::Count(count) => label.child(count.to_string()).into_any_element(),
            Self::Busy => label.child("…").into_any_element(),
            Self::Failed => label.text_color(theme.danger).child("!").into_any_element(),
        }
    }
}

/// Text helpers. GPUI's `truncate()` (nowrap) reuses a max-content
/// measurement and never applies the ellipsis; clamping wrapped lines
/// measures against the real width and ends with one.
pub trait Clamp: Styled + Sized {
    /// Wraps to at most `lines` lines, ending with an ellipsis.
    #[must_use]
    fn clamped(self, lines: usize) -> Self {
        self.overflow_hidden().line_clamp(lines).text_ellipsis()
    }

    /// One line, ending with an ellipsis.
    #[must_use]
    fn one_line(self) -> Self {
        self.clamped(1)
    }
}

impl<T: Styled> Clamp for T {}

impl Reader {
    /// The timeline summary. Hacker News items have no text, so they show
    /// the linked site and the discussion size instead.
    fn row_summary(entry: &Entry) -> String {
        let Some(hn) = &entry.hn else { return entry.summary.clone() };
        let comments = Self::plural(hn.comments.unwrap_or(0), "comment");
        let host =
            entry.url.as_deref().and_then(|url| url.split_once("://")).and_then(|(_, rest)| {
                rest.split(['/', '?', '#']).next().map(|host| host.trim_start_matches("www."))
            });
        match host {
            Some(host) if host != "news.ycombinator.com" => format!("{host} · {comments}"),
            _ => comments,
        }
    }

    /// The timeline's width in this window: its full width, narrowed to
    /// leave the article `ARTICLE_WIDTH_MIN` but no narrower than
    /// `TIMELINE_WIDTH_MIN`.
    fn timeline_width(window: &Window) -> f32 {
        let spare = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - ARTICLE_WIDTH_MIN;
        let width = spare.clamp(TIMELINE_WIDTH_MIN, TIMELINE_WIDTH);
        assert!((TIMELINE_WIDTH_MIN..=TIMELINE_WIDTH).contains(&width));
        width
    }

    /// Wraps `text` to the timeline cell's text width and cuts it after at
    /// most `lines_max` lines, ending a cut on a word with an ellipsis.
    /// Returns the text and the lines it fills.
    ///
    /// GPUI's own `line_clamp` ellipsis truncates to `lines × width` of unwrapped
    /// text, which overflows the last line whenever words wrap early; cutting
    /// at the real wrap boundaries never does.
    fn clamp_lines(
        text: &str,
        weight: FontWeight,
        lines_max: usize,
        window: &Window,
    ) -> (String, usize) {
        assert!(lines_max >= 1);
        let width = Self::timeline_width(window)
            - 2.0 * ROW_INSET
            - ROW_DOT_COLUMN
            - ROW_ICON
            - ROW_ICON_GAP
            - ROW_PADDING_RIGHT;
        let run = TextRun {
            len: text.len(),
            font: Font { weight, ..font(SANS) },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_text(
            SharedString::from(text.to_owned()),
            px(ROW_FONT_SIZE),
            &[run],
            Some(px(width)),
            None,
        );
        let Some(line) = shaped.ok().and_then(|lines| lines.into_iter().next()) else {
            return (text.to_owned(), 1);
        };
        let boundaries = line.wrap_boundaries();
        let Some(boundary) = boundaries.get(lines_max - 1) else {
            return (text.to_owned(), boundaries.len() + 1);
        };
        let runs = &line.unwrapped_layout.runs;
        let cut = runs
            .get(boundary.run_ix)
            .and_then(|run| run.glyphs.get(boundary.glyph_ix))
            .map_or(text.len(), |glyph| glyph.index);
        let kept = text.get(..cut).unwrap_or(text).trim_end();
        // Drop the last word so the ellipsis has room on the last line.
        let kept = kept.rsplit_once(char::is_whitespace).map_or(kept, |(head, _)| head);
        let kept = kept.trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c));
        (format!("{kept}…"), lines_max)
    }

    /// A toolbar floating over the top of its pane's content.
    fn floating_toolbar() -> gpui::Div {
        div().absolute().top_0().left_0().right_0().h(px(TOOLBAR_HEIGHT)).flex().items_center()
    }

    fn tool(
        theme: &Theme,
        id: &'static str,
        icon: &'static str,
        color: Hsla,
        on_click: Listener,
    ) -> impl IntoElement {
        div()
            .id(id)
            .size(px(TOOL_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|button| button.bg(theme.hover))
            .active(|button| button.bg(theme.pressed))
            .on_click(on_click)
            .child(Self::icon_svg(icon, 17.0, color))
    }

    fn icon_svg(name: &'static str, size: f32, color: Hsla) -> AnyElement {
        svg()
            .path(SharedString::from(format!("icons/{name}")))
            .size(px(size))
            .flex_none()
            .text_color(color)
            .into_any_element()
    }

    /// The feed's favicon, or its initial on a tile while it loads or if the
    /// site has none.
    fn favicon(source: &Source, size: f32, theme: &Theme) -> AnyElement {
        let initial: SharedString =
            source.name().chars().next().map_or('·', |c| c.to_ascii_uppercase()).to_string().into();
        let tile_color = theme.sidebar_dim;
        let tile = move || {
            div()
                .size(px(size))
                .rounded(px(size / 8.0))
                .bg(tile_color.opacity(0.25))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(size * 0.6))
                .font_weight(FontWeight::BOLD)
                .text_color(tile_color)
                .child(initial.clone())
                .into_any_element()
        };
        let Some(url) = Self::favicon_url(source) else { return tile() };
        img(ImageSource::from(url))
            .size(px(size))
            .flex_none()
            .rounded(px(size / 8.0))
            .with_fallback(tile.clone())
            .with_loading(tile)
            .into_any_element()
    }

    fn render_image(index: usize, alt: &str, url: &str, theme: &Theme) -> AnyElement {
        let label: SharedString =
            if alt.is_empty() { "Image".into() } else { alt.to_owned().into() };
        let link = theme.link;
        let target = url.to_owned();
        div()
            .id(("image", index))
            .pb_4()
            .cursor_pointer()
            .on_click(move |_, _, cx| cx.open_url(&target))
            .child(
                img(ImageSource::from(SharedString::from(url.to_owned())))
                    .max_w_full()
                    .with_fallback(move || {
                        div().text_color(link).child(label.clone()).into_any_element()
                    }),
            )
            .into_any_element()
    }

    fn render_block(index: usize, block: &Block, theme: &Theme) -> AnyElement {
        let body = div().text_size(px(16.0)).line_height(px(25.0)).text_color(theme.article_body);
        match block {
            Block::Heading { level, text } => {
                let (size, line) = match level {
                    1 => (22.0, 29.0),
                    2 => (19.0, 26.0),
                    3 => (17.0, 24.0),
                    _ => (16.0, 23.0),
                };
                body.pt_3()
                    .pb_2()
                    .text_size(px(size))
                    .line_height(px(line))
                    .font_weight(FontWeight::BOLD)
                    .child(RichTextView::element(("block", index), text, theme))
                    .into_any_element()
            }
            Block::Paragraph(text) => body
                .pb_4()
                .child(RichTextView::element(("block", index), text, theme))
                .into_any_element(),
            Block::Quote { depth, text } => body
                .pb_4()
                .ml(Self::indent(*depth - 1))
                .pl_4()
                .border_l_4()
                .border_color(theme.quote_bar)
                .child(RichTextView::element(("block", index), text, theme))
                .into_any_element(),
            Block::ListItem { depth, marker, text } => {
                let marker = match marker {
                    ListMarker::Bullet => "•".to_owned(),
                    ListMarker::Number(number) => format!("{number}."),
                    ListMarker::Continuation => String::new(),
                };
                body.pb_2()
                    .pl(Self::indent(*depth - 1))
                    .flex()
                    .child(div().w(px(26.0)).flex_none().text_color(theme.dateline).child(marker))
                    .child(div().flex_1().min_w_0().child(RichTextView::element(
                        ("block", index),
                        text,
                        theme,
                    )))
                    .into_any_element()
            }
            Block::Code(code) => div()
                .mb_4()
                .p_4()
                .rounded(px(Shape::ITEM_RADIUS))
                .bg(theme.code_bg)
                .text_color(theme.article_body)
                .font_family(MONO)
                .text_size(px(13.0))
                .line_height(px(20.0))
                .child(SharedString::from(code.clone()))
                .into_any_element(),
            Block::Image { alt, url } => {
                // Past the inline limit: a link.
                let label =
                    if alt.is_empty() { "Image".to_owned() } else { format!("Image: {alt}") };
                let url = url.clone();
                div()
                    .id(("image", index))
                    .mb_4()
                    .text_color(theme.link)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .child(label)
                    .into_any_element()
            }
            Block::Rule => div().my_6().h(px(1.0)).bg(theme.rule).into_any_element(),
        }
    }

    fn plural(count: u32, noun: &str) -> String {
        if count == 1 { format!("1 {noun}") } else { format!("{count} {noun}s") }
    }

    fn indent(depth: u8) -> Pixels {
        px(f32::from(depth) * 20.0)
    }

    fn instant(timestamp: Timestamp) -> Option<jiff::ZonedDateTime> {
        let millis = i64::try_from(timestamp.0).ok()?;
        let instant = jiff::Timestamp::from_millisecond(millis).ok()?;
        Some(instant.to_zoned_datetime(jiff::tz::TimeZone::system()))
    }

    /// `NetNewsWire`'s timeline date: the time for today, else the date.
    fn timeline_date(published: Timestamp, now: Timestamp) -> String {
        let (Some(published), Some(now)) = (Self::instant(published), Self::instant(now)) else {
            return String::new();
        };
        if published.date() == now.date() {
            published.strftime("%-I:%M %p").to_string()
        } else if published.year() == now.year() {
            published.strftime("%b %-d").to_string()
        } else {
            published.strftime("%b %-d, %Y").to_string()
        }
    }

    fn full_date(published: Timestamp) -> String {
        Self::instant(published)
            .map(|date| date.strftime("%b %-d, %Y at %-I:%M %p").to_string())
            .unwrap_or_default()
    }

    /// The site's own `/favicon.ico`. Asking the site, not a favicon service,
    /// keeps the reading list private.
    fn favicon_url(source: &Source) -> Option<SharedString> {
        let site = match &source.kind {
            SourceKind::HackerNews { .. } => "https://news.ycombinator.com".to_owned(),
            kind => source.site_url.clone().unwrap_or_else(|| kind.feed_url()),
        };
        let (scheme, rest) = site.split_once("://")?;
        let host = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty())?;
        Some(format!("{scheme}://{host}/favicon.ico").into())
    }
}
