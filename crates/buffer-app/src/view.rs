//! Rendering the reader: sidebar, entry list, reading pane, and overlays.

use core::fmt::Write as _;

use buffer_core::article::{Block, ListMarker};
use buffer_core::library::{Entry, Source, View as Filter};
use buffer_core::time::{Clock as _, Timestamp};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Stateful,
    Styled, Window, div, list, prelude::*, px, uniform_list,
};

use crate::reader::{Reader, SidebarRow};
use crate::rich_text;
use crate::theme::{MONO, SANS, SERIF, Theme};

const SIDEBAR_WIDTH: f32 = 232.0;
const LIST_WIDTH: f32 = 380.0;
const ROW_HEIGHT: f32 = 76.0;
const READING_WIDTH: f32 = 680.0;

impl Render for Reader {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let root = div()
            .key_context(self.key_context())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(theme.bg_app)
            .text_color(theme.text_1)
            .font_family(SANS)
            .text_size(px(13.0));
        Self::bind_actions(root, cx)
            .child(self.render_sidebar(cx))
            .child(self.render_entries(cx))
            .child(self.render_reading_pane(cx))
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
        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .font_family(SERIF)
                    .text_size(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Buffer"),
            )
            .child(div().id("sidebar").flex_1().overflow_y_scroll().px_2().pb_2().children(rows))
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border_subtle)
                    .text_size(px(11.5))
                    .text_color(theme.text_3)
                    .child(self.fetch_summary()),
            )
    }

    fn fetch_summary(&self) -> String {
        let inflight = self.engine.fetches_inflight();
        if inflight > 0 {
            return format!(
                "Refreshing {inflight} source{}…",
                if inflight == 1 { "" } else { "s" }
            );
        }
        "a add · r refresh · j/k move".to_owned()
    }

    fn render_sidebar_row(
        &self,
        index: usize,
        row: SidebarRow,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let filter = match row {
            SidebarRow::Header(group) => {
                return div()
                    .px_2()
                    .pt_4()
                    .pb_1()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_3)
                    .child(group.label().to_uppercase())
                    .into_any_element();
            }
            SidebarRow::Filter(filter) => filter,
        };
        let library = self.engine.library();
        let (label, trailing): (String, Trailing) = match filter {
            Filter::All => ("All items".to_owned(), Trailing::Count(library.unread_total())),
            Filter::Unread => ("Unread".to_owned(), Trailing::Count(library.unread_total())),
            Filter::Starred => {
                let starred = u32::try_from(library.starred_total()).unwrap_or(u32::MAX);
                ("Starred".to_owned(), Trailing::Count(starred))
            }
            Filter::Source(id) => match library.source(id) {
                Some(source) => (source.title.clone(), self.source_trailing(source)),
                None => (String::new(), Trailing::None),
            },
        };
        let selected = self.filter == filter;
        let icon = match filter {
            Filter::All => "◎",
            Filter::Unread => "●",
            Filter::Starred => "★",
            Filter::Source(_) => "",
        };
        div()
            .id(("sidebar-row", index))
            .flex()
            .items_center()
            .gap_2()
            .h(px(28.0))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.bg_active).text_color(theme.text_1))
            .when(!selected, |row| row.text_color(theme.text_2).hover(|row| row.bg(theme.bg_hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_filter(filter, cx)))
            .when(!icon.is_empty(), |row| {
                row.child(
                    div().w(px(14.0)).text_size(px(11.0)).text_color(theme.accent).child(icon),
                )
            })
            .child(div().flex_1().min_w_0().one_line().child(label))
            .child(trailing.render(&theme))
            .into_any_element()
    }

    fn source_trailing(&self, source: &Source) -> Trailing {
        if self.engine.is_fetching(source.id) {
            Trailing::Busy
        } else if source.last_failure.is_some()
            && source.last_success.is_none_or(|ok| {
                source.last_failure.as_ref().is_some_and(|failure| failure.at > ok)
            })
        {
            Trailing::Failed
        } else {
            Trailing::Count(source.unread)
        }
    }

    fn render_entries(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let title = self.filter_title();
        let count = self.entries.len();
        let body = if self.entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .text_color(theme.text_3)
                .child(
                    div().font_family(SERIF).text_size(px(16.0)).child(self.empty_list_message()),
                )
                .child(div().text_size(px(12.0)).child(self.empty_list_hint()))
                .into_any_element()
        } else {
            uniform_list(
                "entries",
                count,
                cx.processor(|this, range: core::ops::Range<usize>, _window, cx| {
                    range.map(|index| this.render_entry_row(index, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.entry_scroll.clone())
            .flex_1()
            .into_any_element()
        };
        div()
            .w(px(LIST_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .font_family(SERIF)
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .one_line()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_3)
                            .child(format!("{count}")),
                    ),
            )
            .child(body)
    }

    fn filter_title(&self) -> String {
        match self.filter {
            Filter::All => "All items".to_owned(),
            Filter::Unread => "Unread".to_owned(),
            Filter::Starred => "Starred".to_owned(),
            Filter::Source(id) => self
                .engine
                .library()
                .source(id)
                .map(|source| source.title.clone())
                .unwrap_or_default(),
        }
    }

    fn empty_list_hint(&self) -> &'static str {
        match self.filter {
            Filter::Starred => "Press s on an entry to star it",
            Filter::Unread => "Press 1 for everything",
            Filter::Source(_) => "Press r to refresh",
            Filter::All => "Press a to add a source",
        }
    }

    fn empty_list_message(&self) -> String {
        match self.filter {
            Filter::Unread => "All caught up".to_owned(),
            Filter::Starred => "Nothing starred yet".to_owned(),
            Filter::Source(id) => match self.engine.library().source(id) {
                Some(source) if self.engine.is_fetching(id) => {
                    format!("Fetching {}…", source.title)
                }
                Some(Source { last_failure: Some(failure), .. }) => failure.message.clone(),
                _ => "No entries yet".to_owned(),
            },
            Filter::All if self.engine.fetches_inflight() > 0 => {
                "Fetching your sources…".to_owned()
            }
            Filter::All => "No entries yet".to_owned(),
        }
    }

    fn render_entry_row(&self, index: usize, cx: &mut Context<'_, Self>) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let row = div().id(("entry", index)).h(px(ROW_HEIGHT)).w_full();
        let library = self.engine.library();
        let Some(entry) = self.entries.get(index).and_then(|id| library.entry(*id)) else {
            return row;
        };
        let id = entry.id;
        let selected = self.selected == Some(id);
        let source =
            library.source(entry.source).map(|source| source.title.as_str()).unwrap_or_default();
        let mut meta = format!("{source} · {}", relative_time(entry.published, self.clock.now()));
        if let Some(hn) = &entry.hn {
            let points = plural(hn.points.unwrap_or(0), "pt");
            let comments = plural(hn.comments.unwrap_or(0), "comment");
            let _ = write!(meta, " · {points} · {comments}");
        }
        row.flex()
            .cursor_pointer()
            .border_b_1()
            .border_color(theme.border_subtle)
            .when(selected, |row| row.bg(theme.bg_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.bg_hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_entry(id, cx)))
            .child(div().w(px(3.0)).h_full().when(selected, |bar| bar.bg(theme.accent)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(3.0))
                    .pl(px(13.0))
                    .pr_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(11.5))
                            .text_color(theme.text_3)
                            .when(!entry.read, |line| {
                                line.child(div().size(px(6.0)).rounded_full().bg(theme.accent))
                            })
                            .child(div().flex_1().min_w_0().one_line().child(meta))
                            .when(entry.starred, |line| {
                                line.child(div().text_color(theme.accent).child("★"))
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .one_line()
                            .text_size(px(14.0))
                            .when(!entry.read, |title| {
                                title.font_weight(FontWeight::SEMIBOLD).text_color(theme.text_1)
                            })
                            .when(entry.read, |title| title.text_color(theme.text_2))
                            .child(entry.title.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .one_line()
                            .text_size(px(12.5))
                            .text_color(theme.text_3)
                            .child(entry.summary.clone()),
                    ),
            )
    }

    fn render_reading_pane(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let pane = div().flex_1().min_w_0().h_full().flex().flex_col().bg(theme.bg_app);
        if self.selected.is_none() {
            return pane.child(empty_reading_pane(&theme));
        }
        pane.child(
            list(
                self.article.clone(),
                cx.processor(|this, index: usize, _window, cx| this.render_article_item(index, cx)),
            )
            .size_full(),
        )
    }

    fn render_article_item(&self, index: usize, cx: &mut Context<'_, Self>) -> AnyElement {
        let Some(entry) = self.selected.and_then(|id| self.engine.library().entry(id)) else {
            return div().into_any_element();
        };
        let content = if index == 0 {
            self.render_article_header(entry, cx).into_any_element()
        } else {
            match entry.article.blocks.get(index - 1) {
                Some(block) => render_block(index, block, &self.theme),
                None => div().into_any_element(),
            }
        };
        let is_last = index == entry.article.blocks.len();
        div()
            .w_full()
            .flex()
            .justify_center()
            .px_8()
            .when(is_last, |item| item.pb(px(160.0)))
            .child(div().w_full().max_w(px(READING_WIDTH)).child(content))
            .into_any_element()
    }

    fn render_article_header(&self, entry: &Entry, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let library = self.engine.library();
        let source =
            library.source(entry.source).map(|source| source.title.clone()).unwrap_or_default();
        let mut meta = vec![source];
        meta.extend(entry.author.clone());
        meta.push(full_date(entry.published));
        if let Some(hn) = &entry.hn {
            let points = plural(hn.points.unwrap_or(0), "point");
            meta.push(format!("{points} · {}", plural(hn.comments.unwrap_or(0), "comment")));
        }
        let has_link = entry.url.is_some();
        let has_comments = entry.hn.is_some();
        let empty = entry.article.blocks.is_empty();
        div()
            .pt(px(48.0))
            .pb_6()
            .child(
                div()
                    .font_family(SERIF)
                    .text_size(px(30.0))
                    .line_height(px(38.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.title.clone()),
            )
            .child(
                div().mt_3().text_size(px(13.0)).text_color(theme.text_3).child(meta.join(" · ")),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .gap_2()
                    .when(has_link, |bar| {
                        bar.child(
                            button(&theme, "open", "Open ↗", "o").on_click(
                                cx.listener(|this, _, _, cx| this.open_selected(false, cx)),
                            ),
                        )
                    })
                    .when(has_comments, |bar| {
                        bar.child(
                            button(&theme, "comments", "Comments", "c").on_click(
                                cx.listener(|this, _, _, cx| this.open_selected(true, cx)),
                            ),
                        )
                    })
                    .child(
                        button(
                            &theme,
                            "star",
                            if entry.starred { "★ Starred" } else { "☆ Star" },
                            "s",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_star_selected(cx))),
                    )
                    .child(
                        button(
                            &theme,
                            "read",
                            if entry.read { "Mark unread" } else { "Mark read" },
                            "m",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_read_selected(cx))),
                    ),
            )
            .child(div().mt_6().h(px(1.0)).bg(theme.border))
            .when(empty, |header| {
                header.child(
                    div()
                        .mt_6()
                        .font_family(SERIF)
                        .text_size(px(16.0))
                        .text_color(theme.text_3)
                        .child(if has_comments {
                            "A link post. Press o for the article or c for the discussion."
                        } else {
                            "No text in the feed. Press o to read it on the web."
                        }),
                )
            })
    }

    fn render_input(&self) -> impl IntoElement {
        let theme = self.theme;
        let field = self.input.clone().unwrap_or_default();
        let text = if field.text.is_empty() {
            div()
                .text_color(theme.text_3)
                .child("stratechery, hn best, example.com/feed, ~/subs.opml")
        } else {
            div().child(field.text.clone())
        };
        let hint = if field.busy { "Importing…" } else { "enter to add · esc to cancel" };
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(120.0))
            .bg(gpui::black().opacity(0.35))
            .child(
                div()
                    .w(px(520.0))
                    .p_5()
                    .rounded_lg()
                    .bg(theme.bg_elevated)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div().font_family(SERIF).text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).child("Add a source"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px_3()
                            .h(px(36.0))
                            .rounded_md()
                            .border_1()
                            .border_color(theme.accent)
                            .bg(theme.bg_app)
                            .text_size(px(14.0))
                            .child(text.flex_none())
                            .child(div().w(px(1.5)).h(px(18.0)).bg(theme.accent)),
                    )
                    .children(field.error.map(|error| div().text_color(theme.danger).child(error)))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_3)
                            .child(format!("A Substack name or URL, any feed or site URL, hn / hn best, or an OPML file. {hint}")),
                    ),
            )
    }

    fn render_status(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let status = self
            .status
            .clone()
            .unwrap_or_else(|| crate::reader::Status { message: String::new(), is_error: false });
        let color = if status.is_error { theme.danger } else { theme.text_2 };
        div().absolute().bottom_5().left_0().right_0().flex().justify_center().child(
            div()
                .id("status")
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .rounded_lg()
                .bg(theme.bg_elevated)
                .border_1()
                .border_color(if status.is_error { theme.danger } else { theme.border })
                .shadow_md()
                .text_color(color)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.status = None;
                    cx.notify();
                }))
                .child(status.message)
                .child(div().text_color(theme.text_3).child("✕")),
        )
    }
}

/// What the right edge of a sidebar row shows.
enum Trailing {
    None,
    Count(u32),
    Busy,
    Failed,
}

impl Trailing {
    fn render(&self, theme: &Theme) -> AnyElement {
        let label = div().text_size(px(11.5)).flex_none();
        match self {
            Self::None | Self::Count(0) => div().into_any_element(),
            Self::Count(count) => {
                label.text_color(theme.text_3).child(count.to_string()).into_any_element()
            }
            Self::Busy => label.text_color(theme.text_3).child("…").into_any_element(),
            Self::Failed => label.text_color(theme.danger).child("!").into_any_element(),
        }
    }
}

fn button(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
    key: &'static str,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.0))
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(|button| button.bg(theme.bg_hover).text_color(theme.text_1))
        .child(label)
        .child(div().text_size(px(10.5)).text_color(theme.text_3).child(key))
}

fn render_block(index: usize, block: &Block, theme: &Theme) -> AnyElement {
    let body =
        div().font_family(SERIF).text_size(px(17.0)).line_height(px(28.0)).text_color(theme.text_1);
    match block {
        Block::Heading { level, text } => {
            let (size, line) = match level {
                1 => (26.0, 34.0),
                2 => (22.0, 30.0),
                3 => (19.0, 27.0),
                _ => (17.0, 25.0),
            };
            body.pt_4()
                .pb_2()
                .text_size(px(size))
                .line_height(px(line))
                .font_weight(FontWeight::SEMIBOLD)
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
            .border_l_2()
            .border_color(theme.accent_soft)
            .text_color(theme.text_2)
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
                .child(div().w(px(28.0)).flex_none().text_color(theme.text_3).child(marker))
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
            .font_family(MONO)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .child(SharedString::from(code.clone()))
            .into_any_element(),
        Block::Image { alt, url } => {
            let label = if alt.is_empty() { "Image".to_owned() } else { format!("Image: {alt}") };
            let url = url.clone();
            div()
                .id(("image", index))
                .mb_4()
                .text_size(px(13.0))
                .text_color(theme.accent)
                .cursor_pointer()
                .on_click(move |_, _, cx| cx.open_url(&url))
                .child(format!("▣ {label}"))
                .into_any_element()
        }
        Block::Rule => div().my_6().h(px(1.0)).bg(theme.border).into_any_element(),
    }
}

/// Single-line text with an ellipsis. GPUI's `truncate()` (nowrap) reuses a
/// max-content measurement and never applies the ellipsis; clamping a
/// wrapped line to one line measures against the real width.
trait OneLine: Styled + Sized {
    fn one_line(self) -> Self {
        self.overflow_hidden().line_clamp(1).text_ellipsis()
    }
}

impl<T: Styled> OneLine for T {}

fn plural(count: u32, noun: &str) -> String {
    if count == 1 { format!("1 {noun}") } else { format!("{count} {noun}s") }
}

fn indent(depth: u8) -> gpui::Pixels {
    px(f32::from(depth) * 20.0)
}

fn empty_reading_pane(theme: &Theme) -> impl IntoElement {
    let hints = [
        ("j / k", "next / previous entry"),
        ("[ / ]", "previous / next source"),
        ("space", "page down"),
        ("o / c", "open article / HN comments"),
        ("s / m", "star / toggle read"),
        ("a", "add Substack, feed, or OPML"),
        ("r / R", "refresh source / everything"),
        ("A", "mark all read"),
    ];
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .font_family(SERIF)
                        .text_size(px(20.0))
                        .text_color(theme.text_2)
                        .child("Select an article"),
                )
                .child(div().text_color(theme.text_3).child("to start reading")),
        )
        .child(div().flex().flex_col().gap_1().children(hints.map(|(key, what)| {
            div()
                .flex()
                .gap_3()
                .text_size(px(12.0))
                .child(div().w(px(56.0)).text_color(theme.text_2).font_family(MONO).child(key))
                .child(div().text_color(theme.text_3).child(what))
        })))
}

fn instant(timestamp: Timestamp) -> Option<jiff::ZonedDateTime> {
    let millis = i64::try_from(timestamp.0).ok()?;
    let instant = jiff::Timestamp::from_millisecond(millis).ok()?;
    Some(instant.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

/// "now", "5m", "3h", "2d", or a date for older entries.
fn relative_time(published: Timestamp, now: Timestamp) -> String {
    let minutes = now.since(published).as_secs() / 60;
    match minutes {
        0 => "now".to_owned(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        1440..10080 => format!("{}d", minutes / 1440),
        _ => instant(published)
            .map(|date| date.strftime("%b %-d, %Y").to_string())
            .unwrap_or_default(),
    }
}

fn full_date(published: Timestamp) -> String {
    instant(published)
        .map(|date| date.strftime("%A, %B %-d, %Y · %-I:%M %p").to_string())
        .unwrap_or_default()
}
