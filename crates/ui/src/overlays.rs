//! Drawing the modal sheets and context menus. Their behaviour lives in
//! `sheets` and `menus`.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, IntoElement, MouseButton, ParentElement,
    SharedString, Stateful, Styled, anchored, deferred, div, prelude::*, px,
};

use crate::{
    AddFeedField, Deletion, Elevation, Glass, MenuItem, NameTarget, Reader, Shape, Sheet, Theme,
};

/// Small form controls shared by sheets and the toolbar.
#[derive(Clone, Copy, Debug)]
pub struct Controls;

const SHEET_WIDTH: f32 = 460.0;
const FIELD_LABEL_WIDTH: f32 = 64.0;
/// The folder list scrolls past this height.
const FOLDER_LIST_HEIGHT_MAX: f32 = 140.0;
const MENU_WIDTH: f32 = 248.0;
const CONTROL_HEIGHT: f32 = 30.0;

impl Reader {
    /// The open sheet, centred near the top of the window over a dimmed
    /// backdrop that swallows clicks, as a modal must.
    pub fn render_sheet(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let body = match &self.sheet {
            Some(Sheet::AddFeed(_)) => self.render_add_feed(cx),
            Some(Sheet::Name(_)) => self.render_name_sheet(cx),
            Some(Sheet::ConfirmDelete(deletion)) => self.render_delete(*deletion, cx),
            None => div().into_any_element(),
        };
        div()
            .id("sheet-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(96.0))
            .bg(theme.scrim)
            .occlude()
            .child(
                Glass::surface(&theme, theme.glass, Elevation::Sheet)
                    .w(px(SHEET_WIDTH))
                    .p_6()
                    .rounded(px(Shape::SHEET_RADIUS))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(body),
            )
    }

    fn render_add_feed(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let Some(Sheet::AddFeed(sheet)) = &self.sheet else { return div().into_any_element() };
        let finding = sheet.finding.is_some();
        let focus = sheet.focus;
        let url_field = Controls::field(
            &theme,
            "add-url",
            &sheet.url,
            "Web address or Substack name",
            focus == AddFeedField::Url,
        )
        .on_click(cx.listener(|this, _, _, cx| this.focus_add_feed_field(AddFeedField::Url, cx)));
        let name_field = Controls::field(
            &theme,
            "add-name",
            &sheet.name,
            "Optional",
            focus == AddFeedField::Name,
        )
        .on_click(cx.listener(|this, _, _, cx| this.focus_add_feed_field(AddFeedField::Name, cx)));
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sheet(cx));
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.submit_sheet(cx));
        let footer = if finding {
            div().flex_1().text_color(theme.secondary).child("Finding feed…").into_any_element()
        } else {
            div().flex_1().into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).child("Add Feed"))
            .child(Controls::labelled(&theme, "URL:", url_field.into_any_element()))
            .child(Controls::labelled(&theme, "Name:", name_field.into_any_element()))
            .child(Controls::labelled(
                &theme,
                "Folder:",
                self.render_folder_list(focus == AddFeedField::Folder, cx),
            ))
            .children(sheet.error.clone().map(|error| Controls::error_text(&theme, error)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(footer)
                    .child(Controls::button(&theme, "add-cancel", "Cancel", false).on_click(cancel))
                    .child(Controls::button(&theme, "add-ok", "Add", !finding).on_click(add)),
            )
            .into_any_element()
    }

    /// The folder picker: the top level and every folder, one selected.
    fn render_folder_list(&self, focused: bool, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let Some(Sheet::AddFeed(sheet)) = &self.sheet else { return div().into_any_element() };
        let rows = self.folder_choices().into_iter().enumerate().map(|(index, (folder, name))| {
            let chosen = sheet.folder == folder;
            div()
                .id(("folder-choice", index))
                .flex()
                .items_center()
                .gap_2()
                .h(px(26.0))
                .px_2()
                .rounded(px(Shape::ITEM_RADIUS - 2.0))
                .cursor_pointer()
                .when(chosen, |row| row.bg(theme.selection).text_color(theme.on_selection))
                .when(!chosen, |row| row.hover(|row| row.bg(theme.hover)))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_folder(folder, cx)))
                .child(div().w(px(12.0)).child(if chosen { "✓" } else { "" }))
                .child(div().flex_1().min_w_0().overflow_hidden().child(name))
        });
        div()
            .id("folder-list")
            .w_full()
            .max_h(px(FOLDER_LIST_HEIGHT_MAX))
            .overflow_y_scroll()
            .p_1()
            .rounded(px(Shape::FIELD_RADIUS))
            .border_2()
            .border_color(if focused { theme.unread_dot } else { gpui::transparent_black() })
            .bg(theme.control)
            .children(rows)
            .into_any_element()
    }

    fn render_name_sheet(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let Some(Sheet::Name(sheet)) = &self.sheet else { return div().into_any_element() };
        let (title, label, ok, placeholder) = match sheet.target {
            NameTarget::NewFolder => ("New Folder", "Name:", "Create", "Folder name"),
            NameTarget::Folder(_) => ("Rename Folder", "Name:", "Rename", "Folder name"),
            NameTarget::Source(_) => ("Rename Feed", "Name:", "Rename", "The feed’s own name"),
        };
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sheet(cx));
        let submit = cx.listener(|this, _: &ClickEvent, _, cx| this.submit_sheet(cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).child(title))
            .child(Controls::labelled(
                &theme,
                label,
                Controls::field(&theme, "name-field", &sheet.text, placeholder, true)
                    .into_any_element(),
            ))
            .children(sheet.error.clone().map(|error| Controls::error_text(&theme, error)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Controls::button(&theme, "name-cancel", "Cancel", false).on_click(cancel),
                    )
                    .child(Controls::button(&theme, "name-ok", ok, true).on_click(submit)),
            )
            .into_any_element()
    }

    /// `NetNewsWire`'s delete alert.
    fn render_delete(&self, deletion: Deletion, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = self.theme;
        let library = self.engine.library();
        let (title, text) = match deletion {
            Deletion::Source(id) => {
                let name =
                    library.source(id).map(|source| source.name().to_owned()).unwrap_or_default();
                ("Delete Feed", format!("Are you sure you want to delete the “{name}” feed?"))
            }
            Deletion::Folder(id) => {
                let folder =
                    library.folder(id).map(|folder| folder.name.clone()).unwrap_or_default();
                let feeds = library.sources_in(Some(id)).count();
                let inside = match feeds {
                    0 => String::new(),
                    1 => " Its feed will be deleted too.".to_owned(),
                    _ => format!(" Its {feeds} feeds will be deleted too."),
                };
                (
                    "Delete Folder",
                    format!("Are you sure you want to delete the “{folder}” folder?{inside}"),
                )
            }
        };
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sheet(cx));
        let delete = cx.listener(|this, _: &ClickEvent, _, cx| this.submit_sheet(cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).child(title))
            .child(div().text_color(theme.title).line_height(px(19.0)).child(text))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Controls::button(&theme, "delete-cancel", "Cancel", false).on_click(cancel),
                    )
                    .child(Controls::button(&theme, "delete-ok", "Delete", true).on_click(delete)),
            )
            .into_any_element()
    }

    /// The open context menu, drawn above everything at the click.
    pub fn render_menu(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = self.theme;
        let Some(menu) = &self.menu else { return div().into_any_element() };
        let items = menu.items.iter().enumerate().map(|(index, item)| match item {
            MenuItem::Separator => {
                div().my(px(5.0)).mx_3().h(px(1.0)).bg(theme.rule).into_any_element()
            }
            MenuItem::Action(label, action) => {
                let highlighted = menu.highlighted == Some(index);
                let action = action.clone();
                div()
                    .id(("menu-item", index))
                    .h(px(26.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .rounded(px(Shape::ITEM_RADIUS))
                    .cursor_pointer()
                    .when(highlighted, |row| row.bg(theme.selection).text_color(theme.on_selection))
                    .hover(|row| row.bg(theme.selection).text_color(theme.on_selection))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(action.clone(), cx)))
                    .child(
                        div().overflow_hidden().line_clamp(1).text_ellipsis().child(label.clone()),
                    )
                    .into_any_element()
            }
        });
        let items: Vec<AnyElement> = items.collect();
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::close_menu))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::close_menu))
            .child(deferred(
                anchored().position(menu.position).snap_to_window().child(
                    Glass::surface(&theme, theme.glass, Elevation::Menu)
                        .id("menu")
                        .w(px(MENU_WIDTH))
                        .p(px(5.0))
                        .rounded(px(Shape::MENU_RADIUS))
                        .text_size(px(13.0))
                        .text_color(theme.title)
                        .occlude()
                        .children(items),
                ),
            ))
            .into_any_element()
    }
}

impl Reader {
    fn close_menu(
        &mut self,
        _: &gpui::MouseDownEvent,
        _: &mut gpui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.menu = None;
        cx.notify();
    }
}

impl Controls {
    /// A push button; the default one is filled with the accent colour.
    #[must_use]
    pub fn button(
        theme: &Theme,
        id: &'static str,
        label: &'static str,
        default: bool,
    ) -> Stateful<gpui::Div> {
        let (bg, fg): (Hsla, Hsla) = if default {
            (theme.selection, theme.on_selection)
        } else {
            (theme.control, theme.title)
        };
        div()
            .id(id)
            .h(px(CONTROL_HEIGHT))
            .min_w(px(84.0))
            .px_5()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(bg)
            .text_color(fg)
            .text_size(px(13.0))
            .font_weight(if default { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .cursor_pointer()
            .hover(|button| button.opacity(0.88))
            .active(|button| button.opacity(0.75))
            .child(label)
    }

    /// A one-line text field showing `text`, or a placeholder; focused fields
    /// have an accent ring and a caret.
    fn field(
        theme: &Theme,
        id: &'static str,
        text: &str,
        placeholder: &'static str,
        focused: bool,
    ) -> Stateful<gpui::Div> {
        let content = if text.is_empty() {
            div().text_color(theme.secondary).child(placeholder)
        } else {
            div().text_color(theme.title).child(SharedString::from(text.to_owned()))
        };
        let caret = div().w(px(1.5)).h(px(16.0)).bg(theme.unread_dot);
        // The caret goes after the text; the placeholder sits after the caret.
        let (first, second) = if text.is_empty() {
            (caret.into_any_element(), content.into_any_element())
        } else {
            (content.into_any_element(), caret.into_any_element())
        };
        div()
            .id(id)
            .w_full()
            .h(px(CONTROL_HEIGHT + 2.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(Shape::FIELD_RADIUS))
            .border_2()
            .border_color(if focused { theme.unread_dot } else { gpui::transparent_black() })
            .bg(theme.control)
            .text_size(px(13.0))
            .cursor_text()
            .when(focused, |field| field.child(first).child(second))
            .when(!focused, |field| {
                if text.is_empty() {
                    field.child(div().text_color(theme.secondary).child(placeholder))
                } else {
                    field.child(
                        div().text_color(theme.title).child(SharedString::from(text.to_owned())),
                    )
                }
            })
    }

    fn labelled(theme: &Theme, label: &'static str, control: AnyElement) -> impl IntoElement {
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .w(px(FIELD_LABEL_WIDTH))
                    .flex_none()
                    .pt(px(7.0))
                    .text_right()
                    .text_color(theme.secondary)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(control))
    }

    fn error_text(theme: &Theme, error: String) -> impl IntoElement {
        div()
            .pl(px(FIELD_LABEL_WIDTH + 8.0))
            .text_color(theme.danger)
            .line_height(px(18.0))
            .child(error)
    }
}
