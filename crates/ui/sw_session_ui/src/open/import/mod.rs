//! The question File, Import asks before it reads a file (FILE-5), in a dialog over the window: where the file goes.
//! Its track is one of the session's tracks that hold files of its kind, as `session.tapes.onto_tracks` lists them, or
//! a new track; on a track it starts right after the track's end, at the time the file says it was made, or at a time
//! typed in. These are the places of a drop on a lane (FILE-4), asked before the import instead of offered after it.
//! A session without such a track imports at once, on a track of its own. Several files picked at once take one
//! answer, or one each when the person asks about each file. Escape or a click outside leaves every file unread.
//! A track a file would widen says so under its choice before the import starts: how the track stores a sample then,
//! and the earlier runs written anew (FILE-10).
//!
//! In a session holding a dated run, a file without the date its place needs gets no default: the person picks after
//! the last run, at the cursor or at a typed time. When the choices date a file in a session of undated runs, the
//! dialog asks whether those runs are anchored to a date as one group (FILE-13).

use super::model::How;
use super::placing::{Anchor, DATE_WIDTH, Moved, Placing, Start};
use egui::{RadioButton, TextEdit, Ui};
use std::path::PathBuf;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{FileTime, FileTimeSource, OntoStart, OntoTrackOwned, SampleType, SessionError, Widening};
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tip, Tokens};

/// The heading of the choice of the track.
pub const ONTO: &str = "Onto";
/// The heading of the choice of where on the track the file starts.
pub const START: &str = "Start";
/// The button that imports the file where the choices say.
pub const IMPORT: &str = "Import";
/// The button that leaves the file unread.
pub const DONT_IMPORT: &str = "Don't import";
/// The box that asks about each of several files on its own.
pub const EACH_FILE: &str = "Each file";
/// The choice of a track of the file's own.
pub const NEW_TRACK: &str = "New track";
/// The field of the time typed in: its name for a screen reader and a test.
pub const TIME_FIELD: &str = "Import time";

/// What the person answered.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// Import these files as `how` says, after the undated runs are moved as `anchor` says.
    Import {
        /// Where the files go.
        how: How,
        /// The files.
        files: Vec<PathBuf>,
        /// The undated runs to anchor first, asked with the first answer alone.
        anchor: Option<Moved>,
    },
    /// Leave the files asked about unread: nothing to send.
    Skip,
}

/// What a button of the dialog answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Import,
    Skip,
}

/// A file picked to import, with why each track of the question would refuse it.
pub(super) struct Picked {
    /// The file.
    pub(super) file: PathBuf,
    /// The tracks `session.tapes.onto_tracks` listed for it.
    pub(super) tracks: Vec<OntoTrackOwned>,
    /// When it says it was made, as `session.tapes.file_time` read it; `None` for a file without a date.
    pub(super) time: Option<FileTime>,
}

impl Picked {
    /// Whether it goes on a track of its own dated: its header says when it was made (FILE-3).
    pub(super) fn has_header_time(&self) -> bool {
        header_time(self.time)
    }
}

/// Whether `time` is the one a file's header says, which dates a file on a track of its own.
fn header_time(time: Option<FileTime>) -> bool {
    time.is_some_and(|time| time.source == FileTimeSource::Bext)
}

/// A file the question asks about.
struct Asked {
    /// The file.
    file: PathBuf,
    /// How each track takes it, in the order of the question's tracks.
    fits: Vec<Fit>,
    /// When it says it was made.
    time: Option<FileTime>,
}

/// How a track of the question takes a file: why it refuses it, how it widens for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fit {
    /// Why the track refuses the file; `None` when it takes it.
    refused: Option<SessionError>,
    /// How the track widens for the file; `None` when it keeps how it stores a sample.
    widens: Option<Widening>,
}

/// Files picked to import, waiting for the person to say where they go: all of them at once, or one after the other.
pub(super) struct Question {
    /// Tells its dialog from an older question's.
    key: u32,
    /// The files not answered yet.
    files: Vec<Asked>,
    /// The tracks that hold files of their kind, oldest first.
    tracks: Vec<OntoTrackOwned>,
    /// The track chosen: 0 a new one, else the one before it in `tracks`.
    target: usize,
    /// Where on it; none while the person has not said, which a file without a date in a dated session needs.
    start: Option<Start>,
    /// The time typed in: a date in UTC, or a session time as the ruler reads it.
    typed: String,
    /// The session the files go into.
    placing: Placing,
    /// The question of the session's undated runs, asked while the choices date a file, until it is answered.
    anchor: Option<Anchor>,
    /// Whether each file is asked about on its own, the first first; else one answer places them all.
    each: bool,
}

impl Question {
    /// The question `key` about `picked` going into the session `placing` describes, whose tracks are the first
    /// file's: onto the first track that takes all of them, else onto a new one. On that track they start appended,
    /// or in a dated session where they say they were made; a file there without that date gets no start.
    pub(super) fn new(key: u32, picked: Vec<Picked>, placing: Placing) -> Self {
        let tracks = picked.iter().map(|one| one.tracks.clone()).find(|tracks| !tracks.is_empty()).unwrap_or_default();
        let refusals = |listed: &[OntoTrackOwned]| -> Vec<Fit> {
            let fit = |track: &OntoTrackOwned| {
                let one = listed.iter().find(|one| one.track == track.track);
                one.map_or_else(Fit::default, |one| Fit { refused: one.refused, widens: one.widens })
            };
            tracks.iter().map(fit).collect()
        };
        let dated = picked.iter().find_map(|one| one.time).map(|time| time.at);
        let asked = |one: &Picked| Asked {
            file: one.file.clone(),
            fits: refusals(&one.tracks),
            time: one.time,
        };
        let files: Vec<_> = picked.iter().map(asked).collect();
        let mut question = Self {
            key,
            files,
            tracks,
            target: 0,
            start: None,
            typed: String::new(),
            anchor: Anchor::offered(&placing, dated),
            placing,
            each: false,
        };
        let fits = (0..question.tracks.len()).find(|at| question.refused(*at).is_none());
        let start = match fits {
            Some(at) => {
                question.target = at + 1;
                if question.placing.dated { Start::FileTime } else { Start::Append }
            }
            None => Start::FileTime,
        };
        question.start = question.why_not(start).is_none().then_some(start);
        let end = fits.and_then(|at| question.tracks.get(at)).map(|track| track.end).or(question.placing.end);
        question.typed = end.map(|end| question.placing.text(end)).unwrap_or_default();
        question
    }

    /// Shows the dialog for this frame; the answer when the person gave one. The files it answers leave the question.
    pub(super) fn ui(&mut self, ctx: &egui::Context) -> Option<Answer> {
        let named = self.named();
        let outcome = Dialog::new(("sw_session_ui_import", self.key), format!("Import {named}")).show(ctx, |ui, answers| {
            self.body_ui(ui, &named);
            answers.button(ActionButton::new(DONT_IMPORT, format!("Leave {named} unread")), Button::Skip);
            let import = ActionButton::new(IMPORT, format!("Read {named} into the session where the choices say"));
            answers.button(import.primary().disabled_because(self.blocked()), Button::Import);
        })?;
        match outcome {
            DialogOutcome::Answer(Button::Import) => self.import(),
            DialogOutcome::Answer(Button::Skip) => Some(self.skip()),
            DialogOutcome::Dismissed => {
                self.files.clear();
                Some(Answer::Skip)
            }
        }
    }

    /// The choices: the track, the start with the field of the time, and whether each file is asked about.
    fn body_ui(&mut self, ui: &mut Ui, named: &str) {
        let space = Tokens::of_ui(ui).space;
        ui.label(format!("Where {named} goes: onto a track that holds such files, or a track of its own."));
        ui.add_space(space.m);
        self.tracks_ui(ui, named);
        ui.add_space(space.m);
        Tip::new(START).text("Where on its track the file starts").show(ui.strong(START));
        let new = self.target == 0;
        let dates = self.dates();
        for start in Start::ALL {
            let (label, hover) = start.words(new);
            let why = self.why_not(start);
            ui.horizontal(|ui| {
                let radio = ui.add_enabled(why.is_none(), RadioButton::new(self.start == Some(start), label));
                let radio = Tip::new(label).text(hover).off_because(why).show(radio);
                if radio.clicked() {
                    self.start = Some(start);
                }
                if start == Start::At {
                    self.time_ui(ui);
                }
            });
        }
        if let Some(anchor) = self.anchor.as_mut().filter(|_| dates) {
            ui.add_space(space.m);
            anchor.ui(ui, named);
        }
        if self.files.len() > 1 || self.each {
            ui.add_space(space.m);
            let hover = "On: each file is asked about on its own, the first first. Off: one answer places all of them";
            Tip::new(EACH_FILE).text(hover).show(ui.checkbox(&mut self.each, EACH_FILE));
        }
    }

    /// The choice of the track: a new one, or a track of the session, with how the chosen one widens.
    fn tracks_ui(&mut self, ui: &mut Ui, named: &str) {
        let about = format!("The track {named} goes onto: a sound track of the session, or a new track of its own");
        Tip::new(ONTO).text(about).show(ui.strong(ONTO));
        let new = ui.radio(self.target == 0, NEW_TRACK);
        let new = Tip::new(NEW_TRACK).text(format!("{named} goes on a track of its own")).show(new);
        if new.clicked() {
            self.choose_target(0);
        }
        for at in 0..self.tracks.len() {
            let (Some(track), why) = (self.tracks.get(at), self.refused(at)) else {
                continue;
            };
            let onto = track.name.as_str();
            let radio = ui.add_enabled(why.is_none(), RadioButton::new(self.target == at + 1, onto));
            let radio = Tip::new(onto)
                .text(format!("{named} goes onto {onto}"))
                .off_because(why.map(|why| format!("{onto} refuses {named}: {why}")))
                .show(radio);
            if radio.clicked() {
                self.choose_target(at + 1);
            }
            if self.target == at + 1 {
                self.widening_ui(ui, at);
            }
        }
    }

    /// What placing the files asked about now onto the track at `at` of `tracks` widens: a line per file that widens
    /// it, under its choice.
    fn widening_ui(&self, ui: &mut Ui, at: usize) {
        let space = Tokens::of_ui(ui).space;
        let several = self.asked().len() > 1;
        for (file, widens) in self.widenings(at) {
            let line = widening_text(widens);
            let line = if several { format!("{}: {line}", super::name(file)) } else { line };
            ui.horizontal(|ui| {
                ui.add_space(space.l);
                let about = "Every run on a track stores a sample the same way, and no sample may lose a bit: the track goes to \
                     the narrowest type that holds the file and its runs, and its earlier runs are written anew that \
                     way before the file is read. The size is what the copies add to the project";
                Tip::new("Sample type").text(about).show(ui.label(line));
            });
        }
    }

    /// The field of the time typed in; typing there picks At time.
    fn time_ui(&mut self, ui: &mut Ui) {
        let hint = if self.placing.dated {
            "YYYY-MM-DD hh:mm:ss"
        } else {
            "hh:mm:ss.mmm"
        };
        let field = TextEdit::singleline(&mut self.typed).hint_text(hint).desired_width(DATE_WIDTH);
        let about = "The time the file starts at: a date and time in UTC, as 2026-12-17 13:25:00, or a session time as the \
             ruler reads it, hours, minutes, seconds and thousandths, a minus before the session's start. Typing here \
             picks At time";
        let response = Tip::new(TIME_FIELD).text(about).show(ui.add(field));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, TIME_FIELD));
        if response.changed() {
            self.start = Some(Start::At);
        }
    }

    /// Chooses the track: 0 a new one, else the one before it in `tracks`. A start the track cannot follow, or Append,
    /// whose place a new track changes, gives way to the file's time in an undated session, else to none.
    fn choose_target(&mut self, target: usize) {
        if target > self.tracks.len() {
            return;
        }
        let moved = (self.target == 0) != (target == 0);
        self.target = target;
        let appends = moved && self.start == Some(Start::Append);
        if appends || self.start.is_some_and(|start| self.why_not(start).is_some()) {
            self.start = (!self.placing.dated).then_some(Start::FileTime);
        }
    }

    /// Why `start` cannot place the files asked about now on the track chosen.
    fn why_not(&self, start: Start) -> Option<String> {
        let new = self.target == 0;
        match start {
            Start::Append if new => self.end().err(),
            Start::Cursor => self.cursor().err(),
            Start::FileTime if self.placing.dated => {
                let lacks = |asked: &&Asked| if new { !header_time(asked.time) } else { asked.time.is_none() };
                let name = super::name(&self.asked().iter().find(lacks)?.file);
                Some(if new {
                    format!("{name} holds no header time: on a track of its own it would start now, undated")
                } else {
                    format!("{name} holds no date")
                })
            }
            Start::Append | Start::FileTime | Start::At => None,
        }
    }

    /// Whether the choices date a file asked about now: it starts where it says it was made.
    fn dates(&self) -> bool {
        let new = self.target == 0;
        let dated = |asked: &Asked| if new { header_time(asked.time) } else { asked.time.is_some() };
        self.start == Some(Start::FileTime) && self.asked().iter().any(dated)
    }

    /// The question of the session's undated runs, while the choices date a file.
    fn anchor_asked(&self) -> Option<&Anchor> {
        self.anchor.as_ref().filter(|_| self.dates())
    }

    /// Where the session's last run ends.
    fn end(&self) -> Result<SessionTime, String> {
        self.placing.end.ok_or_else(|| "The session holds no run to start after".to_owned())
    }

    /// Where the timeline's cursor rests.
    fn cursor(&self) -> Result<SessionTime, String> {
        self.placing
            .cursor
            .ok_or_else(|| "The timeline shows no cursor: click a lane to put one".to_owned())
    }

    /// Imports the files asked about now where the choices say, after the undated runs are anchored as answered; none
    /// when the choices cannot be followed. The undated runs are asked about once.
    fn import(&mut self) -> Option<Answer> {
        let how = self.how().ok()?;
        let anchor = match self.anchor_asked() {
            Some(anchor) => {
                let moved = anchor.answer(&self.placing).ok()?;
                self.anchor = None;
                moved
            }
            None => None,
        };
        Some(Answer::Import { how, files: self.take_asked(), anchor })
    }

    /// Leaves the files asked about now unread.
    fn skip(&mut self) -> Answer {
        self.take_asked();
        Answer::Skip
    }

    /// Whether every file is answered.
    pub(super) fn is_answered(&self) -> bool {
        self.files.is_empty()
    }

    /// The files the question asks about now: the first alone when each is asked about, else all.
    fn asked(&self) -> &[Asked] {
        let count = if self.each { 1 } else { self.files.len() };
        self.files.get(..count).unwrap_or(&self.files)
    }

    /// Takes the files asked about now out of the question.
    fn take_asked(&mut self) -> Vec<PathBuf> {
        let count = self.asked().len();
        self.files.drain(..count).map(|asked| asked.file).collect()
    }

    /// Why the track at `at` of `tracks` refuses a file asked about now.
    fn refused(&self, at: usize) -> Option<SessionError> {
        self.asked().iter().find_map(|asked| asked.fits.get(at).and_then(|fit| fit.refused))
    }

    /// How the track at `at` of `tracks` widens for each file asked about now that widens it.
    fn widenings(&self, at: usize) -> impl Iterator<Item = (&PathBuf, Widening)> {
        self.asked().iter().filter_map(move |asked| Some((&asked.file, asked.fits.get(at)?.widens?)))
    }

    /// Where the choices place the files, or why they cannot.
    fn how(&self) -> Result<How, String> {
        let start = self.start.ok_or_else(|| format!("Choose where {} starts", self.named()))?;
        if let Some(why) = self.why_not(start) {
            return Err(why);
        }
        match self.target.checked_sub(1) {
            None => self.new_track(start),
            Some(at) => self.onto(at, start),
        }
    }

    /// The files on a new track of their own, from `start`: after the session's last run, its time on the timeline.
    fn new_track(&self, start: Start) -> Result<How, String> {
        Ok(How::New(match start {
            Start::FileTime => None,
            Start::Append => Some(self.end()?),
            Start::Cursor => Some(self.cursor()?),
            Start::At => Some(self.placing.parse(&self.typed)?),
        }))
    }

    /// The files onto the track at `at` of `tracks`, from `start`: after that track's last run; or why it refuses
    /// them.
    fn onto(&self, at: usize, start: Start) -> Result<How, String> {
        let track = self.tracks.get(at).ok_or_else(|| "the track chosen is gone".to_owned())?;
        if let Some(why) = self.refused(at) {
            return Err(format!("{} refuses {}: {why}", track.name.as_str(), self.named()));
        }
        let start = match start {
            Start::Append => OntoStart::Append,
            Start::FileTime => OntoStart::FileTime,
            Start::Cursor => OntoStart::At(self.cursor()?),
            Start::At => OntoStart::At(self.placing.parse(&self.typed)?),
        };
        Ok(How::Onto(track.track, start))
    }

    /// Why Import cannot run now.
    fn blocked(&self) -> Option<String> {
        let anchor = self.anchor_asked().and_then(|anchor| anchor.answer(&self.placing).err());
        self.how().err().or(anchor)
    }

    /// The name of the files asked about now, for the dialog's words.
    fn named(&self) -> String {
        match self.asked() {
            [one] => super::name(&one.file),
            files => format!("{} files", files.len()),
        }
    }
}

/// What `widens` does, in words: "the track becomes 32-bit; its 2 earlier runs are rewritten (+4.0 MiB)".
fn widening_text(widens: Widening) -> String {
    let to = match widens.to {
        SampleType::Int16 => "16-bit",
        SampleType::Int32 => "32-bit",
        SampleType::Float32 => "32-bit float",
        SampleType::Float64 => "64-bit float",
        SampleType::Unknown(_) => "a type a newer Scopewright knows",
    };
    let size = ve_basics::trim::bytes_text(widens.bytes.get());
    match widens.runs.get() {
        1 => format!("the track becomes {to}; its earlier run is rewritten (+{size})"),
        runs => format!("the track becomes {to}; its {runs} earlier runs are rewritten (+{size})"),
    }
}

#[cfg(test)]
mod tests;
