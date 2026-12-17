//! Modal sheets, as `NetNewsWire` has them: Add Feed, New Folder, Rename,
//! and the delete confirmation.
//!
//! A sheet takes the keyboard while it is open: Tab moves between its
//! fields, Return presses the default button, and Escape cancels.

use buffer_engine::Command;
use buffer_ingest::Discovery;
use buffer_library::{FolderId, OpError, SourceId, View as Filter};
use buffer_model::{Bounded, INPUT_BYTES_MAX};
use gpui::{Context, Keystroke};

use crate::Reader;

/// The open sheet.
#[derive(Clone, Debug)]
pub enum Sheet {
    /// Add Feed.
    AddFeed(AddFeed),
    /// New Folder or Rename.
    Name(NameSheet),
    /// The confirmation before deleting a feed or folder.
    ConfirmDelete(Deletion),
}

/// The Add Feed sheet.
#[derive(Clone, Debug, Default)]
pub struct AddFeed {
    /// The address typed.
    pub url: String,
    /// The optional name typed.
    pub name: String,
    /// The folder to file the feed in; `None` is the top level.
    pub folder: Option<FolderId>,
    /// The control that has the keyboard.
    pub focus: AddFeedField,
    /// Why the last attempt failed.
    pub error: Option<String>,
    /// The feed being looked for: subscribed, waiting for its first fetch.
    /// It stays out of the sidebar until found, and is removed if not.
    pub finding: Option<SourceId>,
}

/// The Add Feed sheet's controls, in Tab order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddFeedField {
    #[default]
    /// The address field.
    Url,
    /// The name field.
    Name,
    /// The folder list.
    Folder,
}

/// What a name sheet names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameTarget {
    /// A folder that does not exist yet.
    NewFolder,
    /// An existing folder.
    Folder(FolderId),
    /// A feed.
    Source(SourceId),
}

/// The New Folder and Rename sheets.
#[derive(Clone, Debug)]
pub struct NameSheet {
    /// What is being named.
    pub target: NameTarget,
    /// The name typed.
    pub text: String,
    /// Why the last attempt failed.
    pub error: Option<String>,
}

/// What the delete confirmation deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletion {
    /// A feed.
    Source(SourceId),
    /// A folder and the feeds in it.
    Folder(FolderId),
}

impl Reader {
    /// Opens Add Feed, filing into the selected folder as `NetNewsWire` does.
    pub fn open_add_feed(&mut self, cx: &mut Context<'_, Self>) {
        let folder = self.selected_folder();
        self.open_sheet(Sheet::AddFeed(AddFeed { folder, ..AddFeed::default() }), cx);
    }

    /// Opens New Folder or Rename, prefilled with the current name.
    pub fn open_name_sheet(&mut self, target: NameTarget, cx: &mut Context<'_, Self>) {
        let library = self.engine.library();
        let text = match target {
            NameTarget::NewFolder => String::new(),
            NameTarget::Folder(id) => {
                library.folder(id).map(|f| f.name.clone()).unwrap_or_default()
            }
            NameTarget::Source(id) => {
                library.source(id).map(|source| source.name().to_owned()).unwrap_or_default()
            }
        };
        self.open_sheet(Sheet::Name(NameSheet { target, text, error: None }), cx);
    }

    /// Asks before deleting a feed or folder.
    pub fn confirm_delete(&mut self, deletion: Deletion, cx: &mut Context<'_, Self>) {
        self.open_sheet(Sheet::ConfirmDelete(deletion), cx);
    }

    fn open_sheet(&mut self, sheet: Sheet, cx: &mut Context<'_, Self>) {
        self.menu = None;
        self.status = None;
        self.sheet = Some(sheet);
        cx.notify();
    }

    /// Closes the sheet. A feed still being looked for is abandoned.
    pub fn cancel_sheet(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(Sheet::AddFeed(AddFeed { finding: Some(id), .. })) = self.sheet.take() {
            self.run(Command::RemoveSource(id), cx);
        }
        cx.notify();
    }

    /// Return: the sheet's default button.
    pub fn submit_sheet(&mut self, cx: &mut Context<'_, Self>) {
        match self.sheet.clone() {
            Some(Sheet::AddFeed(sheet)) => self.submit_add_feed(&sheet, cx),
            Some(Sheet::Name(sheet)) => self.submit_name(&sheet, cx),
            Some(Sheet::ConfirmDelete(deletion)) => self.delete(deletion, cx),
            None => {}
        }
        cx.notify();
    }

    fn submit_add_feed(&mut self, sheet: &AddFeed, cx: &mut Context<'_, Self>) {
        if sheet.finding.is_some() {
            return;
        }
        let kind = match Discovery::parse_input(&sheet.url) {
            Ok(kind) => kind,
            Err(error) => return self.set_add_feed_error(error.to_string()),
        };
        let library = self.engine.library();
        if let Some(existing) = library.find_source(&kind).and_then(|id| library.source(id)) {
            let place = existing
                .folder
                .and_then(|id| library.folder(id))
                .map_or_else(String::new, |folder| format!(" in “{}”", folder.name));
            let message = format!("Can’t add this feed because you’ve already added it{place}.");
            return self.set_add_feed_error(message);
        }
        let name = Some(sheet.name.trim().to_owned()).filter(|name| !name.is_empty());
        let command = Command::AddSource { kind: kind.clone(), folder: sheet.folder, name };
        match self.try_run(command, cx) {
            Ok(()) => {
                let id = self.engine.library().find_source(&kind);
                if let Some(Sheet::AddFeed(open)) = &mut self.sheet {
                    open.finding = id;
                    open.error = None;
                }
                self.rebuild_sidebar();
            }
            Err(error) => self.set_add_feed_error(Sheet::sentence(&error)),
        }
    }

    fn set_add_feed_error(&mut self, message: String) {
        if let Some(Sheet::AddFeed(sheet)) = &mut self.sheet {
            sheet.error = Some(message);
        }
    }

    /// Called after every engine change: finishes Add Feed once the feed
    /// being looked for has been fetched, or reports why it could not be.
    pub fn check_finding(&mut self, cx: &mut Context<'_, Self>) {
        let Some(Sheet::AddFeed(AddFeed { finding: Some(id), .. })) = &self.sheet else { return };
        let id = *id;
        let Some(source) = self.engine.library().source(id) else {
            self.sheet = None;
            return;
        };
        if source.last_success.is_some() {
            self.sheet = None;
            self.rebuild_sidebar();
            self.select_filter(Filter::Source(id), cx);
        } else if let Some(failure) = &source.last_failure {
            let message = Sheet::add_feed_failure(&failure.message);
            // Stop looking before unsubscribing, so the removal is not
            // mistaken for the sheet being dismissed.
            if let Some(Sheet::AddFeed(sheet)) = &mut self.sheet {
                sheet.finding = None;
                sheet.error = Some(message);
            }
            self.run_quietly(Command::RemoveSource(id));
        }
    }

    fn submit_name(&mut self, sheet: &NameSheet, cx: &mut Context<'_, Self>) {
        let text = sheet.text.trim().to_owned();
        let command = match sheet.target {
            NameTarget::NewFolder => Command::AddFolder(text),
            NameTarget::Folder(id) => Command::RenameFolder(id, text),
            NameTarget::Source(id) => {
                Command::RenameSource(id, Some(text).filter(|text| !text.is_empty()))
            }
        };
        match self.try_run(command, cx) {
            Ok(()) | Err(OpError::NoChange) => {
                self.sheet = None;
                self.rebuild_sidebar();
            }
            Err(error) => {
                if let Some(Sheet::Name(open)) = &mut self.sheet {
                    open.error = Some(Sheet::sentence(&error));
                }
            }
        }
    }

    fn delete(&mut self, deletion: Deletion, cx: &mut Context<'_, Self>) {
        self.sheet = None;
        let command = match deletion {
            Deletion::Source(id) => Command::RemoveSource(id),
            Deletion::Folder(id) => Command::RemoveFolder(id),
        };
        self.run(command, cx);
    }

    /// A key pressed while a sheet is open. Returns whether it was used.
    pub fn sheet_key(&mut self, keystroke: &Keystroke, cx: &mut Context<'_, Self>) -> bool {
        let shift = keystroke.modifiers.shift;
        match keystroke.key.as_str() {
            "escape" => self.cancel_sheet(cx),
            "enter" => self.submit_sheet(cx),
            "tab" => self.cycle_field(shift),
            "up" | "down" | "space" if self.add_feed_field() == Some(AddFeedField::Folder) => {
                self.cycle_folder(keystroke.key != "up");
            }
            _ => {
                let pasted = if Sheet::is_paste(keystroke) {
                    cx.read_from_clipboard().and_then(|item| item.text())
                } else {
                    None
                };
                let Some(text) = self.focused_text() else { return false };
                return Sheet::edit(text, keystroke, pasted.as_deref());
            }
        }
        true
    }

    fn add_feed_field(&self) -> Option<AddFeedField> {
        match &self.sheet {
            Some(Sheet::AddFeed(sheet)) => Some(sheet.focus),
            _ => None,
        }
    }

    /// The text field with the keyboard focus, if any.
    fn focused_text(&mut self) -> Option<&mut String> {
        match &mut self.sheet {
            Some(Sheet::AddFeed(sheet)) if sheet.finding.is_none() => match sheet.focus {
                AddFeedField::Url => Some(&mut sheet.url),
                AddFeedField::Name => Some(&mut sheet.name),
                AddFeedField::Folder => None,
            },
            Some(Sheet::Name(sheet)) => Some(&mut sheet.text),
            _ => None,
        }
    }

    fn cycle_field(&mut self, backwards: bool) {
        let Some(Sheet::AddFeed(sheet)) = &mut self.sheet else { return };
        let order = [AddFeedField::Url, AddFeedField::Name, AddFeedField::Folder];
        let index = order.iter().position(|field| *field == sheet.focus).unwrap_or(0);
        let next = if backwards { index + order.len() - 1 } else { index + 1 } % order.len();
        sheet.focus = order[next];
    }

    /// Steps the Add Feed folder picker through the top level and each folder.
    fn cycle_folder(&mut self, forwards: bool) {
        let choices = self.folder_choices();
        let Some(Sheet::AddFeed(sheet)) = &mut self.sheet else { return };
        let index = choices.iter().position(|(id, _)| *id == sheet.folder).unwrap_or(0);
        let next = if forwards { index + 1 } else { index + choices.len() - 1 } % choices.len();
        sheet.folder = choices[next].0;
    }

    /// Where a feed can go: the top level, then each folder by name.
    pub fn folder_choices(&self) -> Vec<(Option<FolderId>, String)> {
        let mut folders: Vec<_> = self.engine.library().folders().collect();
        folders.sort_by_cached_key(|folder| (folder.name.to_lowercase(), folder.id));
        let mut choices = vec![(None, "Top Level".to_owned())];
        choices.extend(folders.into_iter().map(|folder| (Some(folder.id), folder.name.clone())));
        choices
    }

    /// Moves the keyboard to one of Add Feed's controls.
    pub fn focus_add_feed_field(&mut self, field: AddFeedField, cx: &mut Context<'_, Self>) {
        if let Some(Sheet::AddFeed(sheet)) = &mut self.sheet {
            sheet.focus = field;
            cx.notify();
        }
    }

    /// Chooses the folder Add Feed files into.
    pub fn pick_folder(&mut self, folder: Option<FolderId>, cx: &mut Context<'_, Self>) {
        if let Some(Sheet::AddFeed(sheet)) = &mut self.sheet {
            sheet.folder = folder;
            sheet.focus = AddFeedField::Folder;
            cx.notify();
        }
    }
}

impl Sheet {
    fn is_paste(keystroke: &Keystroke) -> bool {
        let modifiers = keystroke.modifiers;
        keystroke.key == "v" && (modifiers.control || modifiers.platform)
    }

    /// Applies one keystroke to a single-line text field. Returns whether the
    /// keystroke edited the text (or was swallowed as an unhandled shortcut).
    fn edit(text: &mut String, keystroke: &Keystroke, pasted: Option<&str>) -> bool {
        let modifiers = keystroke.modifiers;
        let command = modifiers.control || modifiers.platform || modifiers.alt;
        match keystroke.key.as_str() {
            "backspace" if command => Self::delete_word(text),
            "backspace" => {
                text.pop();
            }
            "u" if modifiers.control => text.clear(),
            "v" if command => {
                let line = pasted.unwrap_or_default().lines().next().unwrap_or_default();
                Self::push_bounded(text, line.trim());
            }
            _ if command => return false,
            _ => {
                let Some(typed) = keystroke.key_char.as_deref() else { return false };
                if typed.chars().any(char::is_control) {
                    return false;
                }
                Self::push_bounded(text, typed);
            }
        }
        true
    }

    fn delete_word(text: &mut String) {
        let kept = text.trim_end().rfind(char::is_whitespace).map_or(0, |index| index + 1);
        text.truncate(kept);
    }

    fn push_bounded(text: &mut String, addition: &str) {
        let room = INPUT_BYTES_MAX.saturating_sub(text.len());
        text.push_str(Bounded::truncated(addition, room));
        assert!(text.len() <= INPUT_BYTES_MAX);
    }

    /// A library error as a sentence for a sheet.
    fn sentence(error: &OpError) -> String {
        let text = error.to_string();
        let mut chars = text.chars();
        let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
        format!("{first}{}.", chars.as_str())
    }

    /// Why Add Feed failed, in `NetNewsWire`'s words, from the fetch's failure.
    fn add_feed_failure(message: &str) -> String {
        if message.starts_with("not a feed") {
            "Can’t add a feed because no feed was found.".to_owned()
        } else if message.ends_with('.') {
            message.to_owned() // Already a sentence, such as a duplicate feed.
        } else {
            format!("Can’t add this feed because of a download error: “{message}”")
        }
    }
}
