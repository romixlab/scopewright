//! The window of a file any reader may take in: who reads it, how, and what of it is taken in (DATA-15).

mod captures;
mod detail;
mod holds;
mod kept;
mod look;
mod many;
mod notes;
mod parts_ui;
mod readers;
mod sound;
mod tracks;
mod waves;
mod words;

use super::ImportSource;
use super::frame::{Button, Frame};
use super::target::Target;
use detail::table_of;
use egui::{Context, ProgressBar, Role, Ui, WidgetInfo};
use eventfull_table_api::{ConditionOwned, ConditionValueOwned};
use holds::Holds;
use look::Look;
use readers::{Readers, Refusal};
use sw_api_types::DataRoot;
use sw_data::import::{Looked, Offered, ReadAs, ReaderId, Seen};
use sw_data_api::{ConditionSaysOwned, ImportAsOwned, NewImportOwned};
use sw_module_form::Groups;
use sw_modules::Kept;
use ve_theme::loading::RunningBar;
use ve_theme::props::{PropertyRow, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Tip, Tokens, Tone};
use words::{clause, sentence};
use ww_api::prelude::MaxLen;
use ww_si::Ppm;
use ww_si::exact_units::Rounding;
use ww_si::exact_units::prefix::{Centi, One};

pub use holds::PartTaken;
pub use many::{ManyImportWindow, ManyImportWish, ManyLeftOut, ManySource};

/// What the person wants of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum FileImportWish {
    /// The file is looked at with this reader and these settings. The answer goes to [FileImportWindow::looked] or
    /// [FileImportWindow::refused], one for each look, also for one that was stopped.
    Look(ReadAs),
    /// The look that runs is stopped. It is still answered.
    StopLook,
    /// Tables of the file are taken in. The window stays until [FileImportWindow::sent].
    TakeIn(Box<FileTakeIn>),
    /// The sound or the signals that the file has go on tracks of their own. The window stays until [FileImportWindow::sent].
    TakeSound(Box<FileTakeSound>),
    /// The file is taken in as it is, byte for byte. The window stays until [FileImportWindow::sent].
    KeepAsIs(Box<NewImportOwned>),
    /// The import that runs is stopped. [FileImportWindow::sent] says that it was.
    StopImport,
    /// The window closes. Nothing more is taken in; an import asked for before goes on.
    Close,
}

/// Tables of a file to take in.
#[derive(Debug, Clone, PartialEq)]
pub struct FileTakeIn {
    /// What the look the window shows found, and how it read the file: the import takes in that and nothing else.
    pub seen: Seen,
    /// The tables, at least one, in the order of the file.
    pub parts: Vec<PartTaken>,
    /// The note each of them gets.
    pub note: String,
    /// Whether each takes the place of what has its name.
    pub is_replacing: bool,
}

/// A sound, or the signals of a simulation, to take in.
#[derive(Debug, Clone, PartialEq)]
pub struct FileTakeSound {
    /// How the look the window shows read the file.
    pub read_as: ReadAs,
    /// What it found: the import takes in that and nothing else.
    pub looked: Looked,
}

/// What the file becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Becomes {
    Tables,
    File,
}

/// An import that was sent and not answered.
#[derive(Debug, Clone, Copy, Default)]
struct Import {
    done: Option<Ppm<u32>>,
    stop: Stop,
}

/// Whether the person stops the import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stop {
    #[default]
    No,
    /// The app is still to be asked.
    Due,
    Asked,
}

/// The import of a file any reader may take in, open in a window.
///
/// It calls nothing itself: [FileImportWindow::ui] answers what the person wants, and the app gives back what came of it.
pub struct FileImportWindow {
    source: ImportSource,
    becomes: Becomes,
    readers: Readers,
    look: Look,
    /// What the last look that worked found.
    holds: Option<Holds>,
    /// What is shown is not what the reader and its settings, as they are now, give.
    is_stale: bool,
    target: Target,
    /// The person changed a setting or what is taken.
    is_changed: bool,
    import: Option<Import>,
    /// Why the import was refused; ready to show, without its full stop.
    refused: Option<String>,
    /// A field holds the keyboard and something was typed into it.
    is_typing: bool,
}

impl FileImportWindow {
    /// The window of `source`, which the readers `offered` may take. Its first frame wishes for a look with the best of
    /// them; where none is the best, or the best has the network, the person chooses first.
    pub fn new(source: ImportSource, offered: Offered) -> Self {
        let readers = Readers::new(offered);
        let mut look = Look::default();
        look.want();
        Self {
            becomes: if readers.any_takes() || source.no_file().is_some() {
                Becomes::Tables
            } else {
                Becomes::File
            },
            target: Target::new(&source.name),
            source,
            readers,
            look,
            holds: None,
            is_stale: true,
            is_changed: false,
            import: None,
            refused: None,
            is_typing: false,
        }
    }

    /// The window with "Keep as it is" picked; the person may still pick the tables.
    #[must_use]
    pub fn kept(self) -> Self {
        let becomes = if self.source.no_file().is_none() {
            Becomes::File
        } else {
            self.becomes
        };
        Self { becomes, ..self }
    }

    /// The window with the settings `own` in the place of those of the readers, by group and field. What a reader does not take
    /// is left out.
    #[must_use]
    pub fn with_settings(mut self, own: &Groups) -> Self {
        self.readers.set_own(own);
        self
    }

    /// What the person set of the reader chosen, by group and field: only what is not the reader's own.
    pub fn settings(&self) -> Option<&Groups> {
        self.readers.own()
    }

    /// Whether this window is the one for a file with the readers `offered`, and not [ImportWindow](super::ImportWindow):
    /// that one is for a text that `csv`, the reader of the app itself, is the best for.
    pub fn is_for(offered: &Offered, csv: &ReaderId) -> bool {
        let best = offered.best.and_then(|at| offered.readers.get(usize::try_from(at.get()).ok()?));
        best.is_none_or(|best| best.is_program || best.id != *csv)
    }

    /// Takes the answer to the last [FileImportWish::Look]; the error is a sentence. It is thrown away where a newer look
    /// is due.
    pub fn looked(&mut self, looked: Result<Looked, String>) {
        let is_stopped = self.look.is_stopping();
        if !self.look.ended() {
            return;
        }
        match looked {
            Ok(looked) => {
                let stem = self.target.table_name().trim().to_owned();
                self.holds = Some(Holds::new(looked, &stem, self.holds.take()));
                self.is_stale = false;
                // it was about what an older look showed; one stopped for an import is that older look
                if !is_stopped {
                    self.refused = None;
                }
            }
            // the person ended it: nothing is wrong with the file
            Err(_) if is_stopped => {}
            Err(why) => self.look.failed = Some(clause(&why)),
        }
    }

    /// Takes the answer to the last [FileImportWish::Look] where the reader refused a setting: the field `field` of the
    /// group `group`, and why. It stands at its row until the next answer.
    pub fn refused(&mut self, group: &str, field: &str, why: &str) {
        if self.look.ended() {
            let (group, field) = (group.to_owned(), field.to_owned());
            self.look.refusal = Some(Refusal { group, field, why: sentence(why) });
        }
    }

    /// Takes how far the look is that runs; `None` where that is not known.
    pub const fn look_went_on(&mut self, done: Option<Ppm<u32>>) {
        self.look.went_on(done);
    }

    /// Takes how far the import is that was sent; `None` where that is not known.
    pub const fn import_went_on(&mut self, done: Option<Ppm<u32>>) {
        if let Some(import) = &mut self.import {
            import.done = done;
        }
    }

    /// Takes the answer to [FileImportWish::TakeIn] and [FileImportWish::KeepAsIs]: it is done and the window may go, or
    /// why it was refused, failed or stopped, which it shows with everything chosen still there.
    pub fn sent(&mut self, answer: Result<(), String>) {
        if let Err(why) = answer {
            self.import = None;
            self.refused = Some(clause(&why));
        }
    }

    /// A frame of the window over `ctx`; answers what the person wants, at most one thing a frame. Never waits.
    pub fn ui(&mut self, ctx: &Context) -> Option<FileImportWish> {
        let frame = Frame {
            id: "sw_import_ui.file",
            title: self.source.title(),
            was_typing: self.is_typing,
            is_corrected: self.import.is_none() && (self.is_changed || self.target.is_changed()),
        };
        let framed = frame.show(ctx, self, Self::choices, Self::answers);
        self.is_typing = framed.is_typing;
        let wish = match framed.button {
            Some(Button::TakeIn) => self.take_in(),
            Some(Button::Close) => Some(FileImportWish::Close),
            None => None,
        };
        wish.or_else(|| self.next_stop()).or_else(|| self.look.next(&self.readers))
    }

    fn next_stop(&mut self) -> Option<FileImportWish> {
        let import = self.import.as_mut().filter(|import| import.stop == Stop::Due)?;
        import.stop = Stop::Asked;
        Some(FileImportWish::StopImport)
    }

    /// Why what the file holds can't be taken in as it stands.
    fn no_tables(&self) -> Option<String> {
        if let Some(why) = self.readers.problem() {
            return Some(why);
        }
        if self.look.is_busy() {
            return Some("The file is being looked at".to_owned());
        }
        if self.look.refusal.is_some() {
            return Some("The reader refuses a setting. Change it above".to_owned());
        }
        if let Some(why) = &self.look.failed {
            return Some(format!("The file can't be read: {why}"));
        }
        let holds = self.holds.as_ref().filter(|_| !self.is_stale);
        let Some(holds) = holds else {
            return Some("The file was not looked at with these settings".to_owned());
        };
        match &holds.tracks {
            Some(tracks @ Ok(_)) if self.readers.is_program() => return Some(tracks::words(tracks).no_program.to_owned()),
            Some(Ok(_)) => return None,
            Some(Err(why)) => return Some(format!("Its recordings can't be taken in: {why}")),
            None => {}
        }
        holds.problem().or_else(|| match added(&self.target) {
            Ok(added) => holds.clash(&added),
            Err(why) => Some(why),
        })
    }

    /// How the window speaks of what the last look found, where that goes onto the timeline.
    fn tracks(&self) -> Option<&'static tracks::Words> {
        self.holds.as_ref()?.tracks.as_ref().map(tracks::words)
    }

    /// Why it can't be taken in now.
    fn off(&self) -> Option<String> {
        if self.import.is_some() {
            return Some("It is being taken in".to_owned());
        }
        match self.becomes {
            Becomes::Tables if self.tracks().is_some() => self.no_tables(),
            Becomes::Tables => self.no_tables().or_else(|| self.target.note(DataRoot::Data).err()),
            Becomes::File => {
                let no_file = self.source.no_file().map(str::to_owned);
                no_file.or_else(|| self.target.problem(DataRoot::Files))
            }
        }
    }

    fn take_in(&mut self) -> Option<FileImportWish> {
        match self.wish() {
            Ok(wish) => {
                self.refused = None;
                self.import = Some(Import::default());
                // nobody waits for it any more
                self.look.stop();
                Some(wish)
            }
            Err(why) => {
                self.refused = Some(why);
                None
            }
        }
    }

    fn wish(&self) -> Result<FileImportWish, String> {
        if let Some(why) = self.off() {
            return Err(why);
        }
        if self.becomes == Becomes::File {
            return self.as_it_is().map(|new| FileImportWish::KeepAsIs(Box::new(new)));
        }
        let read_as = self.readers.read_as().ok_or("No reader is chosen")??;
        let holds = self.holds.as_ref().ok_or("The file was not looked at")?;
        if holds.tracks.is_some() {
            let looked = holds.looked.clone();
            return Ok(FileImportWish::TakeSound(Box::new(FileTakeSound { read_as, looked })));
        }
        Ok(FileImportWish::TakeIn(Box::new(FileTakeIn {
            seen: holds.looked.seen(read_as),
            parts: holds.taken(&added(&self.target)?)?,
            note: self.target.note(DataRoot::Data)?.as_str().to_owned(),
            is_replacing: self.target.is_replacing(),
        })))
    }

    /// The import that keeps the file as it is.
    fn as_it_is(&self) -> Result<NewImportOwned, String> {
        Ok(NewImportOwned {
            from: self.source.from.clone(),
            becomes: ImportAsOwned::File,
            path: self.target.path(DataRoot::Files)?,
            conditions: MaxLen::default(),
            note: MaxLen::default(),
            replace: self.target.is_replacing(),
        })
    }

    fn choices(&mut self, ui: &mut Ui) {
        if self.import.is_some() {
            self.import_ui(ui);
            return;
        }
        let has_ways = self.has_ways();
        if has_ways {
            self.becomes_ui(ui);
        }
        self.file_ui(ui);
        let space = Tokens::of_ui(ui).space;
        ui.add_space(space.m);
        // who says no is told where nobody knows the file; what a picture is needs no reader to say
        let is_unknown = !has_ways && self.readers.kept == Kept::Unknown;
        if (self.becomes == Becomes::Tables || is_unknown) && self.readers.choice_ui(ui) {
            // what another reader found says nothing about this one
            self.holds = None;
            self.look.forget();
            self.look_again();
        }
        if self.becomes == Becomes::Tables {
            self.tables_ui(ui);
        }
        ui.add_space(space.m);
        // a track keeps what its file says of itself, and no note
        if self.becomes == Becomes::File || self.tracks().is_none() {
            self.target.about_ui(ui, self.becomes == Becomes::Tables);
        }
    }

    /// Asks what a file that is kept is called there, and says how long the file is and what the project does with it.
    fn file_ui(&mut self, ui: &mut Ui) {
        if self.becomes == Becomes::File {
            self.target.name_ui(ui, DataRoot::Files);
        }
        let size = ve_basics::trim::bytes_text(self.source.size.get());
        let kept = self.readers.kept;
        match self.becomes {
            Becomes::File if kept != Kept::Unknown => kept::show(ui, kept, &size),
            Becomes::File => {
                hint(ui, format!("It adds {size} to the project."));
            }
            Becomes::Tables => {
                hint(ui, format!("The file has {size}."));
            }
        }
    }

    /// Whether the file can come in more than one way. Where it can't, there is nothing to choose.
    fn has_ways(&self) -> bool {
        self.readers.any_takes() || self.source.no_file().is_some()
    }

    fn becomes_ui(&mut self, ui: &mut Ui) {
        let no_file = self.source.no_file();
        let no_tables = (!self.readers.any_takes()).then(|| kept::no_tables(self.readers.kept));
        let tables = ("As tables", "What the reader finds in it, with plots, units and export");
        let (label, about) = self.tracks().map_or(tables, |words| words.way);
        let becomes = &mut self.becomes;
        PropertyRow::new("Take it in").tooltip("What it becomes in the project").inline().show(ui, |ui| {
            Segmented::new(becomes)
                .id_salt("sw_import_ui.file_becomes")
                .item_if(Becomes::Tables, label, about, no_tables)
                .item_if(Becomes::File, "Keep as it is", "A file, byte for byte", no_file)
                .show(ui);
        });
    }

    /// Has the file looked at with the reader and the settings as they are.
    const fn look_again(&mut self) {
        self.is_stale = true;
        self.is_changed = true;
        self.look.want();
    }

    /// The settings of the reader, the look that runs, and what the last one found.
    fn tables_ui(&mut self, ui: &mut Ui) {
        if self.readers.problem().is_some() {
            return;
        }
        let space = Tokens::of_ui(ui).space;
        ui.add_space(space.m);
        if self.readers.settings_ui(ui, self.look.refusal.as_ref()) {
            self.look_again();
        }
        ui.add_space(space.m);
        self.look_ui(ui);
        let Some(holds) = &mut self.holds else {
            return;
        };
        let found = &holds.looked.found;
        let parts = found.parts.len();
        let is_of_the_file = |place| table_of(place).is_none_or(|table| table >= parts);
        notes::show(ui, "file", &found.notes, is_of_the_file, |_| None);
        if let Some(tracks) = &mut holds.tracks {
            let is_picked = tracks::show(ui, tracks, &mut self.readers);
            ui.add_space(space.m);
            notes::left_out_ui(ui, &found.left_out);
            if is_picked {
                self.look_again();
            }
            return;
        }
        sound::beside_ui(ui, found);
        let change = parts_ui::show(ui, holds);
        parts_ui::warnings_ui(ui, holds, self.target.condition_count());
        if let Some(change) = change {
            self.is_changed |= holds.change(change);
        }
        ui.add_space(space.m);
        detail::show(ui, holds);
        ui.add_space(space.m);
        notes::left_out_ui(ui, &holds.looked.found.left_out);
        ui.add_space(space.m);
        self.target.replace_ui(ui);
    }

    /// The look that runs, or how the last one ended.
    fn look_ui(&mut self, ui: &mut Ui) {
        if self.look.is_busy() {
            let older = if self.holds.is_some() {
                ". What is shown is from before"
            } else {
                ""
            };
            hint(ui, format!("Looking at the file{older}"));
            progress(ui, self.look.done(), "the look at the file");
            let off = self.look.is_stopping().then_some("It is being stopped");
            let stop = ActionButton::new("Stop looking", "Ends it. The choices stay").disabled_because(off);
            if ui.add(stop).clicked() {
                self.look.stop();
            }
            return;
        }
        if let Some(why) = &self.look.failed {
            let keep = self.source.no_file().map_or(" \"Keep as it is\" takes it in as a file.", |_| "");
            notice(ui, Tone::Crit, format!("The file can't be read: {why}.{keep}"));
        } else if self.is_stale && self.look.refusal.is_none() {
            hint(ui, "The look at the file was stopped.");
        }
        // an import may have failed as the file is another by now
        if self.is_stale || self.refused.is_some() {
            let again = ActionButton::new("Look again", "Looks at the file with the reader and the settings chosen here");
            if ui.add(again).clicked() {
                self.is_stale = true;
                self.look.want();
            }
        }
    }

    /// The import that runs, in place of the choices: they are of no use until it has ended.
    fn import_ui(&mut self, ui: &mut Ui) {
        let Some(import) = &mut self.import else {
            return;
        };
        hint(ui, "It is being taken in. The window can be closed: the import goes on.");
        progress(ui, import.done, "the import");
        let off = (import.stop != Stop::No).then_some("It is being stopped");
        let stop = ActionButton::new("Stop the import", "Ends it. Nothing of it stays in the project, and the choices come back");
        if ui.add(stop.disabled_because(off)).clicked() {
            import.stop = Stop::Due;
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
        let taken = self.holds.as_ref().map_or(0, |holds| holds.tables().1);
        let (label, about) = match (self.becomes, taken) {
            (Becomes::File, _) => ("Add the file".to_owned(), "Adds the file to the project, byte for byte"),
            (Becomes::Tables, _) if let Some(words) = self.tracks() => (words.add.0.to_owned(), words.add.1),
            (Becomes::Tables, 0) => ("Add the tables".to_owned(), "Reads the whole file and adds the tables to the project"),
            (Becomes::Tables, 1) => ("Add the table".to_owned(), "Reads the whole file and adds the table to the project"),
            (Becomes::Tables, taken) => (format!("Add {taken} tables"), "Reads the whole file and adds the tables to the project"),
        };
        let close = if self.import.is_some() {
            ActionButton::new("Close", "Closes the window. The import goes on")
        } else {
            ActionButton::new("Cancel", "Closes the window. Nothing is taken in")
        };
        answers.button(close.key("Esc"), Button::Close);
        answers.button(ActionButton::new(label, about).primary().key("Enter").disabled_because(off), Button::TakeIn);
    }
}

/// The conditions the person added to `target`, as a reader has them; the error is a sentence without its full stop.
fn added(target: &Target) -> Result<Vec<ConditionOwned>, String> {
    let conditions = target.conditions()?;
    let added = conditions.iter().map(|condition| {
        let value = match &condition.says {
            ConditionSaysOwned::Number { value, unit } => ConditionValueOwned::Number { value: *value, unit: unit.as_str().to_owned() },
            ConditionSaysOwned::Text(text) => ConditionValueOwned::Text(text.as_str().to_owned()),
            ConditionSaysOwned::Unknown(_) => return Err("A condition has a value this version does not know".to_owned()),
        };
        Ok(ConditionOwned { name: condition.name.as_str().to_owned(), value })
    });
    added.collect()
}

/// How far `what` is: a part of it where that is known, else that it runs.
fn progress(ui: &mut Ui, done: Option<Ppm<u32>>, what: &str) {
    let Some(done) = done else {
        ui.add(RunningBar::new().waiting_for(what));
        return;
    };
    // a reader may say any number
    let part = done.to_saturating::<One, f32>(Rounding::Truncate).get().clamp(0.0, 1.0);
    let percent = done.to_saturating::<Centi, u32>(Rounding::Truncate).get().min(100);
    let says = format!("{percent} %");
    let bar = ui.add(ProgressBar::new(part).text(says.as_str()));
    bar.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, format!("Progress of {what}: {says}")));
    Tip::new("Progress").value(says).text("How far it is, as the reader says").show(bar);
}
