//! Rendering the reader in `NetNewsWire`'s three-pane layout: the sidebar of
//! smart feeds and folders, the timeline, and the article.

use buffer_core::article::{Block, ListMarker};
use buffer_core::library::{Entry, Source, View as Filter};
use buffer_core::source::SourceGroup;
use buffer_core::time::{Clock as _, Timestamp};
use gpui::{
    AnyElement, ClickEvent, Context, Font, FontWeight, Hsla, ImageSource, IntoElement,
    ParentElement, Pixels, Render, SharedString, Stateful, Styled, TextRun, Window, div, font, img,
    list, prelude::*, px, retain_all, svg, uniform_list,
};

use crate::images::favicon_url;
use crate::reader::{ARTICLE_TAIL, Reader, SidebarRow};
use crate::rich_text;
use crate::theme::{MONO, SANS, Theme};

const SIDEBAR_WIDTH: f32 = 236.0;
const TIMELINE_WIDTH: f32 = 380.0;
const TOOLBAR_HEIGHT: f32 = 52.0;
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
const ROW_PADDING_RIGHT: f32 = 14.0;
const ROW_ICON_GAP: f32 = 10.0;

type Listener = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

impl Render for Reader {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let root = div()
            .key_context(self.key_context())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(theme.pane)
            .text_color(theme.title)
            .font_family(SANS)
            .text_size(px(13.0));
        Self::bind_actions(root, cx)
            .child(self.render_sidebar(cx))
            .child(self.render_timeline(cx))
            .child(self.render_detail(cx))
            .children(self.input.is_some().then(|| self.render_input()))
            .children(self.status.is_some().then(|| self.render_status(cx)))
    }
}

impl Reader {
    fn render_sidebar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let rows: Vec<AnyElement> = self
            .sidebar
            .iter()
            .enumerate()
            .map(|(index, row)| self.render_sidebar_row(index, *row, cx))
            .collect();
        let refresh = cx.listener(|this, _: &ClickEvent, _, cx| this.refresh_all(cx));
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.open_input(cx));
        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.rule)
            .child(
                toolbar(&theme)
                    .justify_end()
                    .child(tool(&theme, "refresh", "refresh.svg", theme.icon, Box::new(refresh)))
                    .child(tool(&theme, "add", "plus.svg", theme.icon, Box::new(add))),
            )
            .child(div().id("sidebar").flex_1().overflow_y_scroll().px_2().pb_2().children(rows))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .text_size(px(11.0))
                    .text_color(theme.sidebar_dim)
                    .one_line()
                    .child(self.fetch_summary()),
            )
    }

    fn fetch_summary(&self) -> String {
        let inflight = self.engine.fetches_inflight();
        match inflight {
            0 => "⌃N add a feed · ⇧R refresh".to_owned(),
            1 => "Refreshing 1 feed…".to_owned(),
            _ => format!("Refreshing {inflight} feeds…"),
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
                return div()
                    .px_2()
                    .pt_3()
                    .pb_1()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.sidebar_dim)
                    .child(label)
                    .into_any_element();
            }
            SidebarRow::Filter(filter) => filter,
        };
        let library = self.engine.library();
        let (label, unread) = match filter {
            Filter::Today => ("Today".to_owned(), self.counts.today),
            Filter::All | Filter::Unread => ("All Unread".to_owned(), library.unread_total()),
            Filter::Starred => ("Starred".to_owned(), self.counts.starred),
            Filter::Group(group) => {
                (group.label().to_owned(), library.unread_in(filter, Timestamp::ZERO))
            }
            Filter::Source(id) => match library.source(id) {
                Some(source) => (source.title.clone(), source.unread),
                None => (String::new(), 0),
            },
        };
        let selected = self.filter == filter;
        let source = match filter {
            Filter::Source(id) => library.source(id),
            _ => None,
        };
        let disclosure = match filter {
            Filter::Group(group) => Some(self.render_disclosure(group, cx)),
            _ => None,
        };
        let indent = match filter {
            Filter::Source(_) => px(20.0),
            Filter::Group(_) => px(0.0),
            _ => px(6.0),
        };
        let trailing = source.map_or(Trailing::Count(unread), |source| self.trailing(source));
        div()
            .id(("sidebar-row", index))
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(28.0))
            .pl(indent)
            .pr_2()
            .rounded_md()
            .cursor_pointer()
            .text_color(theme.sidebar_text)
            .when(selected, |row| row.bg(theme.sidebar_selected))
            .when(!selected, |row| row.hover(|row| row.bg(theme.hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_filter(filter, cx)))
            .children(disclosure)
            .child(self.sidebar_icon(filter, source))
            .child(div().flex_1().min_w_0().one_line().child(label))
            .child(trailing.render(&theme))
            .into_any_element()
    }

    fn render_disclosure(&self, group: SourceGroup, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let collapsed = self.collapsed.contains(&group);
        let icon = if collapsed { "chevron-right.svg" } else { "chevron-down.svg" };
        div()
            .id(("disclosure", group as usize))
            .size(px(14.0))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_folder(group, cx);
            }))
            .child(icon_svg(icon, 11.0, theme.sidebar_dim))
            .into_any_element()
    }

    fn sidebar_icon(&self, filter: Filter, source: Option<&Source>) -> AnyElement {
        let theme = self.theme;
        match filter {
            Filter::Today => icon_svg("sun.svg", 16.0, theme.icon_today),
            Filter::All | Filter::Unread => icon_svg("all-unread.svg", 16.0, theme.icon_folder),
            Filter::Starred => icon_svg("star-fill.svg", 16.0, theme.icon_star),
            Filter::Group(_) => icon_svg("folder.svg", 16.0, theme.icon_folder),
            Filter::Source(_) => match source {
                Some(source) => favicon(source, 16.0, &theme),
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

    fn render_timeline(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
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
            .flex_1()
            .into_any_element()
        };
        div()
            .w(px(TIMELINE_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.pane)
            .border_r_1()
            .border_color(theme.rule)
            .child(
                toolbar(&theme)
                    .pl(px(ROW_DOT_COLUMN))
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
                    .child(tool(
                        &theme,
                        "mark-all-read",
                        "mark-all-read.svg",
                        theme.icon,
                        Box::new(mark_all),
                    )),
            )
            .child(body)
    }

    fn filter_title(&self) -> String {
        match self.filter {
            Filter::Today => "Today".to_owned(),
            Filter::All | Filter::Unread => "All Unread".to_owned(),
            Filter::Starred => "Starred".to_owned(),
            Filter::Group(group) => group.label().to_owned(),
            Filter::Source(id) => self
                .engine
                .library()
                .source(id)
                .map(|source| source.title.clone())
                .unwrap_or_default(),
        }
    }

    fn empty_timeline_message(&self) -> String {
        match self.filter {
            Filter::Today if self.engine.fetches_inflight() > 0 => {
                "Fetching your feeds…".to_owned()
            }
            Filter::Today => "Nothing new today".to_owned(),
            Filter::All | Filter::Unread => "All caught up".to_owned(),
            Filter::Starred => "Press S to star an article".to_owned(),
            Filter::Group(_) => "No articles".to_owned(),
            Filter::Source(id) => match self.engine.library().source(id) {
                Some(source) if self.engine.is_fetching(id) => {
                    format!("Fetching {}…", source.title)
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
        let row = div().id(("entry", index)).h(px(ROW_HEIGHT)).w_full().px(px(4.0)).py(px(2.0));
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
            clamp_lines(&entry.title, FontWeight::SEMIBOLD, ROW_TITLE_LINES_MAX, window);
        let summary_lines = ROW_TEXT_LINES - title_lines;
        let summary = row_summary(entry);
        let summary = if summary.is_empty() {
            summary
        } else {
            clamp_lines(&summary, FontWeight::NORMAL, summary_lines, window).0
        };
        let feed = source.map(|source| source.title.clone()).unwrap_or_default();
        let feed = match &entry.hn {
            Some(hn) => format!("{feed} · {} points", hn.points.unwrap_or(0)),
            None => feed,
        };
        let cell = div()
            .size_full()
            .flex()
            .rounded_lg()
            .pt(px(6.0))
            .pb(px(8.0))
            .pr(px(ROW_PADDING_RIGHT))
            .cursor_pointer()
            .when(selected, |cell| cell.bg(theme.selection))
            .when(!selected, |cell| cell.hover(|cell| cell.bg(theme.hover)))
            .child(
                div().w(px(ROW_DOT_COLUMN)).flex_none().flex().justify_center().pt(px(5.0)).child(
                    div().size(px(8.0)).rounded_full().when(!entry.read, |dot| {
                        dot.bg(if selected { theme.on_selection } else { theme.unread_dot })
                    }),
                ),
            )
            .child(div().flex_none().pt(px(2.0)).child(match source {
                Some(source) => favicon(source, ROW_ICON, &theme),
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
                                    .child(timeline_date(entry.published, self.clock.now())),
                            ),
                    ),
            )
            .when(entry.starred, |cell| {
                cell.child(div().flex_none().pt(px(2.0)).child(icon_svg(
                    "star-fill.svg",
                    11.0,
                    if selected { theme.on_selection } else { theme.icon_star },
                )))
            });
        row.on_click(cx.listener(move |this, _, _, cx| this.select_entry(id, cx))).child(cell)
    }

    fn render_detail(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let entry = self.selected.and_then(|id| self.engine.library().entry(id));
        let pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.pane)
            .child(self.render_detail_toolbar(entry, cx));
        let Some(entry) = entry else {
            return pane.child(empty_detail(&theme));
        };
        // One image cache per article: switching articles drops the last
        // article's decoded images.
        pane.child(
            div().flex_1().min_h_0().image_cache(retain_all(("article", entry.id.0))).child(
                list(
                    self.article.clone(),
                    cx.processor(|this, index: usize, _window, cx| {
                        this.render_article_item(index, cx)
                    }),
                )
                .size_full(),
            ),
        )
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
        toolbar(&theme)
            .gap_1()
            .child(tool(
                &theme,
                "toggle-read",
                read_icon,
                enabled(theme.icon),
                Box::new(toggle_read),
            ))
            .child(tool(&theme, "star", star_icon, enabled(star_color), Box::new(star)))
            .child(tool(&theme, "next-unread", "next-unread.svg", theme.icon, Box::new(next)))
            .when(has_comments, |bar| {
                bar.child(tool(&theme, "comments", "comments.svg", theme.icon, Box::new(comments)))
            })
            .child(tool(&theme, "open", "compass.svg", enabled(theme.icon), Box::new(open)))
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
                    render_image(block, alt, url, &self.theme)
                }
                Some(other) => render_block(block, other, &self.theme),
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
        let feed = source.map(|source| source.title.clone()).unwrap_or_default();
        let mut dateline = full_date(entry.published);
        if let Some(hn) = &entry.hn {
            let points = plural(hn.points.unwrap_or(0), "point");
            let comments = plural(hn.comments.unwrap_or(0), "comment");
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
                    .children(source.map(|source| favicon(source, 48.0, &theme))),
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

    fn render_input(&self) -> impl IntoElement {
        let theme = self.theme;
        let field = self.input.clone().unwrap_or_default();
        let text = if field.text.is_empty() {
            div()
                .text_color(theme.secondary)
                .child("stratechery, hn best, example.com/feed, ~/subs.opml")
        } else {
            div().child(field.text.clone())
        };
        let hint = if field.busy { "Importing…" } else { "Return to add · Esc to cancel" };
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(120.0))
            .bg(gpui::black().opacity(0.3))
            .child(
                div()
                    .w(px(520.0))
                    .p_5()
                    .rounded_xl()
                    .bg(theme.elevated)
                    .border_1()
                    .border_color(theme.rule)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).child("Add a Feed"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px_3()
                            .h(px(32.0))
                            .rounded_md()
                            .border_2()
                            .border_color(theme.unread_dot)
                            .bg(theme.pane)
                            .text_size(px(13.0))
                            .child(text.flex_none())
                            .child(div().w(px(1.5)).h(px(16.0)).bg(theme.unread_dot)),
                    )
                    .children(field.error.map(|error| div().text_color(theme.danger).child(error)))
                    .child(div().text_size(px(11.5)).text_color(theme.secondary).child(format!(
                        "A Substack name or URL, any feed or site URL, hn / hn best, or an OPML file. {hint}"
                    ))),
            )
    }

    fn render_status(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let status = self
            .status
            .clone()
            .unwrap_or_else(|| crate::reader::Status { message: String::new(), is_error: false });
        let color = if status.is_error { theme.danger } else { theme.title };
        div().absolute().bottom_5().left_0().right_0().flex().justify_center().child(
            div()
                .id("status")
                .px_4()
                .py_2()
                .rounded_lg()
                .bg(theme.elevated)
                .border_1()
                .border_color(theme.rule)
                .shadow_md()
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
enum Trailing {
    Count(u32),
    Busy,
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

/// The timeline summary. Hacker News items have no text, so they show
/// the linked site and the discussion size instead.
fn row_summary(entry: &Entry) -> String {
    let Some(hn) = &entry.hn else { return entry.summary.clone() };
    let comments = plural(hn.comments.unwrap_or(0), "comment");
    let host = entry.url.as_deref().and_then(|url| url.split_once("://")).and_then(|(_, rest)| {
        rest.split(['/', '?', '#']).next().map(|host| host.trim_start_matches("www."))
    });
    match host {
        Some(host) if host != "news.ycombinator.com" => format!("{host} · {comments}"),
        _ => comments,
    }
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
    let width = TIMELINE_WIDTH
        - 8.0 // The row's horizontal padding.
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

fn toolbar(theme: &Theme) -> gpui::Div {
    div()
        .h(px(TOOLBAR_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .px_3()
        .border_b_1()
        .border_color(theme.rule)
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
        .size(px(30.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(|button| button.bg(theme.hover))
        .on_click(on_click)
        .child(icon_svg(icon, 18.0, color))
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
        source.title.chars().next().map_or('·', |c| c.to_ascii_uppercase()).to_string().into();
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
    let Some(url) = favicon_url(source) else { return tile() };
    img(ImageSource::from(url))
        .size(px(size))
        .flex_none()
        .rounded(px(size / 8.0))
        .with_fallback(tile.clone())
        .with_loading(tile)
        .into_any_element()
}

fn render_image(index: usize, alt: &str, url: &str, theme: &Theme) -> AnyElement {
    let label: SharedString = if alt.is_empty() { "Image".into() } else { alt.to_owned().into() };
    let link = theme.link;
    let target = url.to_owned();
    div()
        .id(("image", index))
        .pb_4()
        .cursor_pointer()
        .on_click(move |_, _, cx| cx.open_url(&target))
        .child(
            img(ImageSource::from(SharedString::from(url.to_owned()))).max_w_full().with_fallback(
                move || div().text_color(link).child(label.clone()).into_any_element(),
            ),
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
                .child(rich_text::element(("block", index), text, theme))
                .into_any_element()
        }
        Block::Paragraph(text) => {
            body.pb_4().child(rich_text::element(("block", index), text, theme)).into_any_element()
        }
        Block::Quote { depth, text } => body
            .pb_4()
            .ml(indent(*depth - 1))
            .pl_4()
            .border_l_4()
            .border_color(theme.quote_bar)
            .child(rich_text::element(("block", index), text, theme))
            .into_any_element(),
        Block::ListItem { depth, marker, text } => {
            let marker = match marker {
                ListMarker::Bullet => "•".to_owned(),
                ListMarker::Number(number) => format!("{number}."),
                ListMarker::Continuation => String::new(),
            };
            body.pb_2()
                .pl(indent(*depth - 1))
                .flex()
                .child(div().w(px(26.0)).flex_none().text_color(theme.dateline).child(marker))
                .child(div().flex_1().min_w_0().child(rich_text::element(
                    ("block", index),
                    text,
                    theme,
                )))
                .into_any_element()
        }
        Block::Code(code) => div()
            .mb_4()
            .p_3()
            .rounded_md()
            .bg(theme.code_bg)
            .text_color(theme.article_body)
            .font_family(MONO)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .child(SharedString::from(code.clone()))
            .into_any_element(),
        Block::Image { alt, url } => {
            // Past the inline limit: a link.
            let label = if alt.is_empty() { "Image".to_owned() } else { format!("Image: {alt}") };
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

/// Text helpers. GPUI's `truncate()` (nowrap) reuses a max-content
/// measurement and never applies the ellipsis; clamping wrapped lines
/// measures against the real width and ends with one.
trait Clamp: Styled + Sized {
    fn clamped(self, lines: usize) -> Self {
        self.overflow_hidden().line_clamp(lines).text_ellipsis()
    }

    fn one_line(self) -> Self {
        self.clamped(1)
    }
}

impl<T: Styled> Clamp for T {}

fn plural(count: u32, noun: &str) -> String {
    if count == 1 { format!("1 {noun}") } else { format!("{count} {noun}s") }
}

fn indent(depth: u8) -> Pixels {
    px(f32::from(depth) * 20.0)
}

fn empty_detail(theme: &Theme) -> impl IntoElement {
    let hints = [
        ("space", "scroll, then next unread"),
        ("n  /  -", "next / previous unread"),
        ("↑  ↓  a  z", "previous / next article, feed"),
        ("r  s", "toggle read / star"),
        ("k  o  l", "mark all read / older read / all and next"),
        ("b  c", "open in browser / HN comments"),
        (",  .", "collapse / expand folder"),
        ("⌃N  ⇧R", "add a feed / refresh all"),
    ];
    div().flex_1().flex().flex_col().items_center().justify_center().gap_4().child(
        div().flex().flex_col().gap_1().children(hints.map(|(key, what)| {
            div()
                .flex()
                .gap_3()
                .text_size(px(12.0))
                .child(div().w(px(84.0)).text_color(theme.title).font_family(MONO).child(key))
                .child(div().text_color(theme.secondary).child(what))
        })),
    )
}

fn instant(timestamp: Timestamp) -> Option<jiff::ZonedDateTime> {
    let millis = i64::try_from(timestamp.0).ok()?;
    let instant = jiff::Timestamp::from_millisecond(millis).ok()?;
    Some(instant.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

/// `NetNewsWire`'s timeline date: the time for today, else the date.
fn timeline_date(published: Timestamp, now: Timestamp) -> String {
    let (Some(published), Some(now)) = (instant(published), instant(now)) else {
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
    instant(published)
        .map(|date| date.strftime("%b %-d, %Y at %-I:%M %p").to_string())
        .unwrap_or_default()
}
