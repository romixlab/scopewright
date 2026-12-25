//! The window of one import.

mod columns;
mod columns_ui;
mod controls;
mod read;
mod rows;
mod target;
mod text;

use egui::{Context, Event, Key, ScrollArea, Ui};
use read::Read;
use sw_api_types::DataRoot;
use sw_data_api::{CsvChoicesOwned, ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned};
use target::Target;
use ve_theme::props::{PropertyRow, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Dialog, DialogOutcome, Tokens, Tone};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// Width of the window, in points.
const WIDTH: f32 = 780.0;
/// The share of the app's window the choices take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.7;

/// What is to be taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSource {
    /// Where it comes from.
    pub from: ImportFromOwned,
    /// What it is called, `sweep.csv`; empty for a pasted text. It comes from outside.
    pub name: String,
    /// How long it is.
    pub size: Bytes<u64>,
}

/// What the person wants of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportWish {
    /// The first rows as these choices read them, or as `data.preview_import` guesses with none; the answer goes to
    /// [ImportWindow::previewed]. Choices without a column ask for a guess of the columns under the other choices.
    Preview(Option<Box<CsvChoicesOwned>>),
    /// It is taken in: as a table, or as it is ("Keep as it is"). The window stays until [ImportWindow::sent].
    TakeIn(Box<NewImportOwned>),
    /// It becomes a track of the timeline instead, and the window closes. The times are those of the column the last
    /// preview named in its `times`, which is always kept.
    AsTrack(Box<CsvChoicesOwned>),
    /// The window closes. Nothing more is taken in; what [ImportWish::TakeIn] asked for before goes on.
    Close,
}

/// What it is taken in as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Becomes {
    Table,
    File,
    Track,
}

/// What a preview is asked for, the one that asks for more the greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Due {
    /// The rows under the choices as they are.
    Rows,
    /// The columns too, guessed under the other choices.
    Columns,
    /// All of it is guessed.
    Guess,
}

/// What a button of the window answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Close,
    TakeIn,
}

/// One import, open in a window.
pub struct ImportWindow {
    source: ImportSource,
    becomes: Becomes,
    /// How the text is read; `None` until the first preview came.
    read: Option<Read>,
    /// Why the last preview failed.
    failed: Option<String>,
    /// The preview to wish for next.
    due: Option<Due>,
    /// The preview wished for and not answered.
    waiting: Option<Due>,
    /// What the preview that failed was to bring: the next one brings it too.
    lost: Option<Due>,
    target: Target,
    /// It was sent, and no refusal came.
    is_sent: bool,
    /// Why the import was refused.
    refused: Option<String>,
    /// A field holds the keyboard and something was typed into it.
    is_typing: bool,
}

impl ImportWindow {
    /// The window of `source`. Its first frame wishes for a preview with a guess.
    pub fn new(source: ImportSource) -> Self {
        Self {
            target: Target::new(&source.name),
            source,
            becomes: Becomes::Table,
            read: None,
            failed: None,
            due: Some(Due::Guess),
            waiting: None,
            lost: None,
            is_sent: false,
            refused: None,
            is_typing: false,
        }
    }

    /// Takes the answer to the last [ImportWish::Preview]; the error is a sentence. What the person corrected stays.
    pub fn previewed(&mut self, preview: Result<ImportPreviewOwned, String>) {
        let asked = self.waiting.take().unwrap_or(Due::Rows);
        let preview = match preview {
            Ok(preview) => preview,
            Err(why) => {
                self.failed = Some(sw_panels::shown(why.trim_end_matches('.')));
                // a text that can't be guessed is read as the person says
                self.read.get_or_insert_with(Read::blank);
                self.lost = Some(asked.min(Due::Columns));
                return;
            }
        };
        (self.failed, self.lost) = (None, None);
        match &mut self.read {
            // what was corrected while a guess was on its way stays
            Some(read) if asked < Due::Guess || read.is_corrected() => {
                let is_older = read.take(preview, asked >= Due::Columns);
                if is_older {
                    self.want(Due::Rows);
                }
            }
            _ => self.read = Some(Read::new(preview)),
        }
    }

    /// Takes the answer to [ImportWish::TakeIn]: the import runs and the window may go, or why it was refused, which it
    /// shows with everything typed still there.
    pub fn sent(&mut self, answer: Result<(), String>) {
        if let Err(why) = answer {
            self.is_sent = false;
            self.refused = Some(sw_panels::shown(why.trim_end_matches('.')));
        }
    }

    /// A frame of the window over `ctx`; answers what the person wants, at most one thing a frame. Never waits.
    pub fn show(&mut self, ctx: &Context) -> Option<ImportWish> {
        let (is_escape, is_typed) = ctx.input(|input| (input.key_pressed(Key::Escape), input.events.iter().any(is_typing)));
        // Escape has already taken the keyboard from the field
        let was_typing = self.is_typing;
        let height = ctx.content_rect().height() * HEIGHT_SHARE;
        let outcome = Dialog::new("sw_import_ui", self.title()).width(WIDTH).show(ctx, |ui, answers| {
            // Without a least height it would keep that of the first frame, before the first rows are there.
            ScrollArea::vertical()
                .id_salt("sw_import_ui.choices")
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| self.choices(ui));
            self.answers(ui, answers);
        });
        self.is_typing = ctx.text_edit_focused() && (was_typing || is_typed);
        let wish = match outcome {
            Some(DialogOutcome::Answer(Button::TakeIn)) => self.take_in(),
            Some(DialogOutcome::Answer(Button::Close)) => Some(ImportWish::Close),
            // the first Escape ends the typing, and a click beside the window throws no corrections away
            Some(DialogOutcome::Dismissed) if is_escape && was_typing || !is_escape && self.is_corrected() => None,
            Some(DialogOutcome::Dismissed) => Some(ImportWish::Close),
            None => None,
        };
        wish.or_else(|| self.next_preview())
    }

    fn title(&self) -> String {
        if self.source.name.is_empty() {
            "Import the pasted text".to_owned()
        } else {
            format!("Import {}", sw_panels::shown_name(&self.source.name))
        }
    }

    /// Whether the person changed anything a click beside the window would lose.
    fn is_corrected(&self) -> bool {
        self.target.is_changed() || self.read.as_ref().is_some_and(Read::is_corrected)
    }

    /// Has a preview asked for, in place of one still due that asks for less.
    fn want(&mut self, due: Due) {
        self.due = self.due.max(Some(due));
    }

    /// The next preview to wish for: one at a time, with the choices as they are by then.
    fn next_preview(&mut self) -> Option<ImportWish> {
        if self.waiting.is_some() {
            return None;
        }
        // what a preview that failed was to bring is still missing
        let due = self.due?.max(self.lost.take().unwrap_or(Due::Rows));
        self.due = Some(due);
        let choices = match (&self.read, due) {
            (None, _) | (_, Due::Guess) => None,
            (Some(read), _) if read.layout_problem().is_some() => return None,
            (Some(read), Due::Columns) => Some(Box::new(read.without_columns())),
            // two columns of one name are read by nobody: the rows wait until that is put right
            (Some(read), Due::Rows) if read.problem().is_some() => return None,
            (Some(read), Due::Rows) => match read.choices() {
                Ok(choices) => Some(Box::new(choices)),
                Err(why) => {
                    (self.due, self.failed) = (None, Some(why));
                    return None;
                }
            },
        };
        self.due = None;
        self.waiting = Some(due);
        Some(ImportWish::Preview(choices))
    }

    /// The root its entry gets.
    const fn root(&self) -> DataRoot {
        match self.becomes {
            Becomes::Table | Becomes::Track => DataRoot::Data,
            Becomes::File => DataRoot::Files,
        }
    }

    /// Why it can't be kept as it is.
    fn no_file(&self) -> Option<&'static str> {
        matches!(self.source.from, ImportFromOwned::Kept(_)).then_some("The project keeps this file already")
    }

    /// Why it can't be a track.
    fn no_track(&self) -> Option<&'static str> {
        match &self.read {
            None => Some("The first rows are not read, so no column of times is known"),
            Some(read) if read.columns().is_empty() => Some("The first rows are not read, so no column of times is known"),
            Some(read) if read.times().is_none() => Some("No column holds times"),
            Some(read) if !read.keeps_times() => Some("The column that holds the times is not kept"),
            Some(_) => None,
        }
    }

    /// Why the text can't be read as it stands.
    fn no_table(&self) -> Option<String> {
        if let Some(why) = &self.failed {
            return Some(format!("The text can't be read as a table: {why}"));
        }
        let Some(read) = &self.read else {
            return Some("The first rows are not read yet".to_owned());
        };
        let problem = read
            .not_taken
            .clone()
            .or_else(|| read.layout_problem().map(str::to_owned))
            .or_else(|| read.problem());
        problem.or_else(|| (self.due.is_some() || self.waiting.is_some()).then(|| "The first rows are being read again".to_owned()))
    }

    /// Why it can't be taken in now.
    fn off(&self) -> Option<String> {
        if self.is_sent {
            return Some("It is being taken in".to_owned());
        }
        match self.becomes {
            Becomes::Table => self.no_table().or_else(|| self.target.problem(DataRoot::Data)),
            Becomes::File => self.no_file().map(str::to_owned).or_else(|| self.target.problem(DataRoot::Files)),
            Becomes::Track => self.no_table().or_else(|| self.no_track().map(str::to_owned)),
        }
    }

    fn take_in(&mut self) -> Option<ImportWish> {
        self.refused = None;
        match self.wish() {
            Ok(wish) => {
                self.is_sent = true;
                Some(wish)
            }
            Err(why) => {
                self.refused = Some(why);
                None
            }
        }
    }

    fn wish(&self) -> Result<ImportWish, String> {
        let choices = || self.read.as_ref().ok_or_else(|| "The first rows are not read yet".to_owned())?.choices();
        let (becomes, conditions) = match self.becomes {
            Becomes::Track => return Ok(ImportWish::AsTrack(Box::new(choices()?))),
            Becomes::Table => (ImportAsOwned::Table(Some(choices()?)), self.target.conditions()?),
            Becomes::File => (ImportAsOwned::File, MaxLen::default()),
        };
        Ok(ImportWish::TakeIn(Box::new(NewImportOwned {
            from: self.source.from.clone(),
            becomes,
            path: self.target.path(self.root())?,
            conditions,
            note: self.target.note()?,
            replace: self.target.is_replacing(),
        })))
    }

    fn choices(&mut self, ui: &mut Ui) {
        self.becomes_ui(ui);
        if self.becomes != Becomes::Track {
            self.target.name_ui(ui, self.root());
        }
        hint(ui, self.size_text());
        if self.becomes != Becomes::File {
            self.table_ui(ui);
        }
        if self.becomes != Becomes::Track {
            ui.add_space(Tokens::of_ui(ui).space.m);
            self.target.about_ui(ui, self.becomes == Becomes::Table);
        }
    }

    fn becomes_ui(&mut self, ui: &mut Ui) {
        let (no_file, no_track) = (self.no_file(), self.no_track());
        let track = self.read.as_ref().and_then(Read::times_text);
        let track = format!("A track of the timeline, each row at its time. {}", track.unwrap_or_default());
        let becomes = &mut self.becomes;
        PropertyRow::new("Take it in").tooltip("What it becomes in the project").inline().show(ui, |ui| {
            Segmented::new(becomes)
                .id_salt("sw_import_ui.becomes")
                .item(Becomes::Table, "As a table", "Rows with plots, units and export")
                .item_if(Becomes::File, "Keep as it is", "A file, byte for byte", no_file)
                .item_if(Becomes::Track, "As a track", track, no_track)
                .show(ui);
        });
    }

    /// The size it adds to the project.
    fn size_text(&self) -> String {
        let text = |size: u64| ve_basics::trim::bytes_text(size);
        match self.becomes {
            Becomes::File => format!("It adds {} to the project.", text(self.source.size.get())),
            Becomes::Table | Becomes::Track => match self.read.as_ref().and_then(|read| read.stored(self.source.size)) {
                Some(stored) => format!("It adds about {} to the project, going by the first rows.", text(stored.get())),
                None => format!("The text has {}. What it adds is known once its first rows are read.", text(self.source.size.get())),
            },
        }
    }

    /// The button that asks for a preview again after one that failed.
    fn again_ui(&mut self, ui: &mut Ui, is_reading: bool) {
        if self.failed.is_none() {
            return;
        }
        let again = ActionButton::new("Read again", "Reads the first rows again: as chosen here, or with a new guess while nothing is");
        let off = is_reading.then_some("The first rows are being read");
        if ui.add(again.disabled_because(off)).clicked() {
            let is_guess = self.read.as_ref().is_none_or(|read| read.columns().is_empty() && !read.is_corrected());
            self.want(if is_guess { Due::Guess } else { Due::Rows });
        }
    }

    /// How the text is read, its columns and its first rows.
    fn table_ui(&mut self, ui: &mut Ui) {
        if let Some(why) = &self.failed {
            notice(
                ui,
                Tone::Crit,
                format!("The text can't be read as a table: {why}. \"Keep as it is\" takes it in as a file."),
            );
        }
        let is_reading = self.waiting.is_some() || self.due.is_some();
        self.again_ui(ui, is_reading);
        let Some(read) = &mut self.read else {
            if is_reading {
                hint(ui, "Reading the first rows");
            }
            return;
        };
        let space = Tokens::of_ui(ui).space;
        ui.add_space(space.m);
        let text = text::show(ui, read);
        let mut columns = None;
        // while nothing was read there is only how to read it
        if !(self.failed.is_some() && read.columns().is_empty()) {
            ui.add_space(space.m);
            columns = columns_ui::show(ui, read);
            ui.add_space(space.m);
            rows::show(ui, read, is_reading);
        }
        if let Some(due) = text.max(columns) {
            self.want(due);
        }
    }

    /// What was refused, and the buttons.
    fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        if let Some(why) = &self.refused {
            notice(ui, Tone::Crit, format!("It was not taken in: {why}."));
        }
        let off = self.off();
        if let Some(why) = &off {
            hint(ui, format!("{why}."));
        }
        let (label, about) = match self.becomes {
            Becomes::Table => ("Add the table", "Reads the whole text and adds the table to the project"),
            Becomes::File => ("Add the file", "Adds the file to the project, byte for byte"),
            Becomes::Track => ("Make a track", "Reads the whole text and adds a track to the timeline"),
        };
        let close = if self.is_sent {
            ActionButton::new("Close", "Closes the window. The import goes on")
        } else {
            ActionButton::new("Cancel", "Closes the window. Nothing is taken in")
        };
        answers.button(close.key("Esc"), Button::Close);
        answers.button(ActionButton::new(label, about).primary().key("Enter").disabled_because(off), Button::TakeIn);
    }
}

/// Whether `event` changes the text of the field that holds the keyboard.
const fn is_typing(event: &Event) -> bool {
    matches!(
        event,
        Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. }
    )
}
