//! The question File, Import asks before it reads a file (FILE-5), in a dialog over the window: where the file goes.
//! Its track is one of the session's tracks that hold files of its kind, as `session.tapes.onto_tracks` lists them, or
//! a new track; on a track it starts right after the track's end, at the time the file says it was made, or at a time
//! typed in. These are the places of a drop on a lane (FILE-4), asked before the import instead of offered after it.
//! A session without such a track imports at once, on a track of its own. Several files picked at once take one
//! answer, or one each when the person asks about each file. Escape or a click outside leaves every file unread.

use super::model::How;
use egui::{RadioButton, TextEdit, Ui};
use std::path::PathBuf;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_session_api::{OntoStart, OntoTrackOwned, SessionError};
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tokens};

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

/// How wide the field of the time is, in points.
const TIME_WIDTH: f32 = 110.0;

/// Where on its track the file starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// Right after the track's end.
    Append,
    /// At the time the file says it was made; on a new track, the time its header says, else now.
    FileTime,
    /// At the time typed in.
    At,
}

impl Start {
    /// Its words in the choice and what it does, on a track of the session or on a new one.
    const fn words(self, new: bool) -> (&'static str, &'static str) {
        match (self, new) {
            (Self::Append, _) => ("Append", "The file starts right after the last file on the track"),
            (Self::FileTime, false) => (
                "At file time",
                "The file starts at the time it says it was made: its header, else its modified time",
            ),
            (Self::FileTime, true) => (
                "At header time",
                "The new track starts at the time the file's header says (a Broadcast WAV's bext), else now",
            ),
            (Self::At, _) => ("At time", "The file starts at the session time typed in the field beside"),
        }
    }

    /// The starts the choice offers on a track of the session, or on a new one, which has no end to append to.
    const fn offered(new: bool) -> &'static [Self] {
        if new {
            &[Self::FileTime, Self::At]
        } else {
            &[Self::Append, Self::FileTime, Self::At]
        }
    }
}

/// What the person answered.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// Import these files as this says.
    Import(How, Vec<PathBuf>),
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
}

/// Files picked to import, waiting for the person to say where they go: all of them at once, or one after the other.
pub(super) struct Question {
    /// Tells its dialog from an older question's.
    key: u32,
    /// The files not answered yet, with why each track refuses each, in the order of `tracks`.
    files: Vec<(PathBuf, Vec<Option<SessionError>>)>,
    /// The tracks that hold files of their kind, oldest first.
    tracks: Vec<OntoTrackOwned>,
    /// The track chosen: 0 a new one, else the one before it in `tracks`.
    target: usize,
    /// Where on it.
    start: Start,
    /// The time typed in, as the ruler reads session time.
    typed: String,
    /// Whether each file is asked about on its own, the first first; else one answer places them all.
    each: bool,
}

impl Question {
    /// The question `key` about `picked`, whose tracks are the first file's: onto the first track that takes all of
    /// them, appended, else onto a new one.
    pub(super) fn new(key: u32, picked: Vec<Picked>) -> Self {
        let tracks = picked.iter().map(|one| one.tracks.clone()).find(|tracks| !tracks.is_empty()).unwrap_or_default();
        let refusals = |listed: &[OntoTrackOwned]| -> Vec<Option<SessionError>> {
            let refused = |track: &OntoTrackOwned| listed.iter().find(|one| one.track == track.track).and_then(|one| one.refused);
            tracks.iter().map(refused).collect()
        };
        let files: Vec<_> = picked.iter().map(|one| (one.file.clone(), refusals(&one.tracks))).collect();
        let mut question = Self {
            key,
            files,
            tracks,
            target: 0,
            start: Start::FileTime,
            typed: String::new(),
            each: false,
        };
        let fits = (0..question.tracks.len()).find(|at| question.refused(*at).is_none());
        if let Some(at) = fits {
            (question.target, question.start) = (at + 1, Start::Append);
        }
        let end = fits
            .and_then(|at| question.tracks.get(at))
            .map_or(SessionTime::new(Nanos::new(0)), |track| track.end);
        question.typed = sw_panels::clock::text(end);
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
        ui.strong(ONTO)
            .on_hover_text(format!("The track {named} goes onto: a sound track of the session, or a new track of its own"));
        let new = ui.radio(self.target == 0, NEW_TRACK).on_hover_text(format!("{named} goes on a track of its own"));
        if new.clicked() {
            self.choose_target(0);
        }
        for at in 0..self.tracks.len() {
            let (Some(track), why) = (self.tracks.get(at), self.refused(at)) else {
                continue;
            };
            let radio = ui.add_enabled(why.is_none(), RadioButton::new(self.target == at + 1, track.name.as_str()));
            let radio = match why {
                Some(why) => radio.on_disabled_hover_text(format!("{} refuses {named}: {why}", track.name.as_str())),
                None => radio.on_hover_text(format!("{named} goes onto {}", track.name.as_str())),
            };
            if radio.clicked() {
                self.choose_target(at + 1);
            }
        }
        ui.add_space(space.m);
        ui.strong(START).on_hover_text("Where on its track the file starts, in session time");
        let new = self.target == 0;
        for start in Start::offered(new) {
            let (label, hover) = start.words(new);
            ui.horizontal(|ui| {
                if ui.radio(self.start == *start, label).on_hover_text(hover).clicked() {
                    self.start = *start;
                }
                if *start == Start::At {
                    self.time_ui(ui);
                }
            });
        }
        if self.files.len() > 1 || self.each {
            ui.add_space(space.m);
            let hover = "On: each file is asked about on its own, the first first. Off: one answer places all of them";
            ui.checkbox(&mut self.each, EACH_FILE).on_hover_text(hover);
        }
    }

    /// The field of the time typed in; typing there picks At time.
    fn time_ui(&mut self, ui: &mut Ui) {
        let field = TextEdit::singleline(&mut self.typed).hint_text("hh:mm:ss.mmm").desired_width(TIME_WIDTH);
        let response = ui.add(field).on_hover_text(
            "The session time the file starts at, as the ruler reads it: hours, minutes, seconds and thousandths; a \
             minus before the session's start. Typing here picks At time",
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, TIME_FIELD));
        if response.changed() {
            self.start = Start::At;
        }
    }

    /// Chooses the track: 0 a new one, else the one before it in `tracks`. A start the track does not offer gives way
    /// to the file's time.
    fn choose_target(&mut self, target: usize) {
        if target > self.tracks.len() {
            return;
        }
        self.target = target;
        if !Start::offered(target == 0).contains(&self.start) {
            self.start = Start::FileTime;
        }
    }

    /// Imports the files asked about now where the choices say; none when they cannot be followed.
    fn import(&mut self) -> Option<Answer> {
        let how = self.how().ok()?;
        Some(Answer::Import(how, self.take_asked()))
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
    fn asked(&self) -> &[(PathBuf, Vec<Option<SessionError>>)] {
        let count = if self.each { 1 } else { self.files.len() };
        self.files.get(..count).unwrap_or(&self.files)
    }

    /// Takes the files asked about now out of the question.
    fn take_asked(&mut self) -> Vec<PathBuf> {
        let count = self.asked().len();
        self.files.drain(..count).map(|(file, _)| file).collect()
    }

    /// Why the track at `at` of `tracks` refuses a file asked about now.
    fn refused(&self, at: usize) -> Option<SessionError> {
        self.asked().iter().find_map(|(_, refused)| refused.get(at).copied().flatten())
    }

    /// Where the choices place the files, or why they cannot.
    fn how(&self) -> Result<How, String> {
        let at =
            || sw_panels::clock::parse(&self.typed).ok_or_else(|| format!("\"{}\" is no time: type it as hh:mm:ss.mmm", self.typed.trim()));
        let Some(index) = self.target.checked_sub(1) else {
            return Ok(match self.start {
                Start::At => How::New(Some(at()?)),
                Start::Append | Start::FileTime => How::New(None),
            });
        };
        let track = self.tracks.get(index).ok_or_else(|| "the track chosen is gone".to_owned())?;
        if let Some(why) = self.refused(index) {
            return Err(format!("{} refuses {}: {why}", track.name.as_str(), self.named()));
        }
        let start = match self.start {
            Start::Append => OntoStart::Append,
            Start::FileTime => OntoStart::FileTime,
            Start::At => OntoStart::At(at()?),
        };
        Ok(How::Onto(track.track, start))
    }

    /// Why Import cannot run now.
    fn blocked(&self) -> Option<String> {
        self.how().err()
    }

    /// The name of the files asked about now, for the dialog's words.
    fn named(&self) -> String {
        match self.asked() {
            [(one, _)] => super::name(one),
            files => format!("{} files", files.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, How, Picked, Question, Start};
    use std::path::PathBuf;
    use sw_api::sw_api_types::ww_si::Nanos;
    use sw_api::sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
    use sw_api::sw_session_api::{OntoStart, OntoTrackOwned, SessionError};
    use ww_api::prelude::MaxLen;

    const STEREO: SessionError = SessionError::OtherChannels { track: 2, file: 1 };

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn track(nonce: u64, name: &str, refused: Option<SessionError>) -> OntoTrackOwned {
        let track = TrackRef { run: RunId { record: [1; 16], nonce }, track: TrackId(nonce) };
        OntoTrackOwned {
            track,
            name: MaxLen::new(name.to_owned()).expect("short"),
            end: at(2_000_000_000),
            refused,
        }
    }

    fn picked(file: &str, tracks: Vec<OntoTrackOwned>) -> Picked {
        Picked { file: PathBuf::from(file), tracks }
    }

    fn files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn it_starts_appended_on_the_first_track_that_takes_the_file() {
        let tracks = vec![track(1, "stereo.wav", Some(STEREO)), track(2, "a.wav", None)];
        let mut question = Question::new(0, vec![picked("b.wav", tracks)]);
        assert_eq!(question.typed, "00:00:02.000", "the time offered is the track's end");
        let Some(Answer::Import(how, files)) = question.import() else {
            panic!("Import answers")
        };
        assert_eq!(how, How::Onto(track(2, "a.wav", None).track, OntoStart::Append));
        assert_eq!(files, [PathBuf::from("b.wav")]);
        assert!(question.is_answered());
    }

    #[test]
    fn a_refusing_track_or_a_bad_time_blocks_import_a_new_track_offers_no_append() {
        let mut question = Question::new(3, vec![picked("b.wav", vec![track(1, "stereo.wav", Some(STEREO))])]);
        question.choose_target(1);
        assert!(question.blocked().is_some_and(|why| why.contains("refuses")), "{:?}", question.blocked());
        assert_eq!(question.import(), None);
        question.choose_target(0);
        assert_eq!(question.start, Start::FileTime, "no end to append to");
        question.start = Start::At;
        question.typed = "soon".to_owned();
        assert!(question.blocked().is_some_and(|why| why.contains("no time")));
        question.typed = "0:05".to_owned();
        assert_eq!(question.import(), Some(Answer::Import(How::New(Some(at(5_000_000_000))), files(&["b.wav"]))));
    }

    #[test]
    fn several_files_take_one_answer_or_one_each() {
        let fits = || vec![track(1, "a.wav", None)];
        let refuses = vec![track(1, "a.wav", Some(STEREO))];
        let all = || vec![picked("b.wav", fits()), picked("c.wav", refuses.clone()), picked("d.wav", fits())];
        let mut question = Question::new(0, all());
        assert_eq!(question.target, 0, "one file refuses the track: all go onto new tracks");
        assert_eq!(question.import(), Some(Answer::Import(How::New(None), files(&["b.wav", "c.wav", "d.wav"]))));
        assert!(question.is_answered());

        let mut question = Question::new(1, all());
        question.each = true;
        question.choose_target(1);
        question.start = Start::Append;
        let onto = How::Onto(fits()[0].track, OntoStart::Append);
        assert_eq!(question.import(), Some(Answer::Import(onto, files(&["b.wav"]))));
        assert!(question.blocked().is_some_and(|why| why.contains("c.wav")), "c.wav alone refuses the track");
        assert_eq!(question.skip(), Answer::Skip);
        assert_eq!(question.import(), Some(Answer::Import(onto, files(&["d.wav"]))));
        assert!(question.is_answered());
    }
}
