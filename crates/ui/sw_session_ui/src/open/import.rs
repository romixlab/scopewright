//! The question File, Import asks before it reads a file (FILE-5), on the bottom bar: where the file goes. Its track
//! is one of the session's tracks that hold files of its kind, as `session.onto_tracks` lists them, or a new track;
//! on a track it starts right after the track's end, at the time the file says it was made, or at a time typed in.
//! These are the places of a drop on a lane (FILE-4), asked before the import instead of offered after it. A session
//! without such a track imports at once, on a track of its own. Several files picked at once take one answer, or
//! one each when the person asks about each file.

use super::model::How;
use egui::{TextEdit, Ui};
use std::path::PathBuf;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_session_api::{OntoStart, OntoTrackOwned, SessionError};
use ve_dash::Item;
use ve_theme::Tone;
use ww_si::Index;
use ww_si::units::Entry;

/// The label of the choice of the track.
pub const ONTO: &str = "Onto";
/// The label of the choice of where on the track the file starts.
pub const START: &str = "Start";
/// The button that imports the file where the choices say.
pub const IMPORT: &str = "Import";
/// The button that leaves the file unread.
pub const DONT_IMPORT: &str = "Don't import";
/// The toggle that asks about each of several files on its own.
pub const EACH_FILE: &str = "Each file";
/// The choice of a track of the file's own.
pub const NEW_TRACK: &str = "New track";
/// The field of the time typed in: its name for a screen reader and a test.
pub const TIME_FIELD: &str = "Import time";
/// The id of the bar's cell that holds the field of the time; the app draws it with `Files::time_ui`.
pub const IMPORT_TIME: &str = "open.import.time";

/// How wide the field of the time is on the bar, in points.
const TIME_WIDTH: f32 = 110.0;
/// The start of the ids of the question's bar items.
const PREFIX: &str = "open.import.";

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
    /// Its words in the choice: on a track of the session, or on a new one.
    const fn label(self, new: bool) -> &'static str {
        match (self, new) {
            (Self::Append, _) => "Append",
            (Self::FileTime, false) => "At file time",
            (Self::FileTime, true) => "At header time",
            (Self::At, _) => "At time",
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

/// What the person answered with a click.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// Import these files as this says.
    Import(How, Vec<PathBuf>),
    /// Leave the files asked about unread, or change how the question asks: nothing to send.
    Nothing,
}

/// A file picked to import, with why each track of the question would refuse it.
pub(super) struct Picked {
    /// The file.
    pub(super) file: PathBuf,
    /// The tracks `session.onto_tracks` listed for it.
    pub(super) tracks: Vec<OntoTrackOwned>,
}

/// Files picked to import, waiting for the person to say where they go: all of them at once, or one after the other.
pub(super) struct Question {
    /// Its items' ids hold it; a click on an older question's finds none.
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

    /// Whether the bar shows the field of the time.
    pub(super) fn asks_time(&self) -> bool {
        self.start == Start::At
    }

    /// The bar's items: the files' name, the choice of the track and of the start, the time when it is typed in,
    /// whether each file is asked about, Import and Don't import.
    pub(super) fn items(&self) -> Vec<Item> {
        let named = self.named();
        let id = |what: &str| format!("{PREFIX}{}.{what}", self.key);
        let mut onto = vec![NEW_TRACK.to_owned()];
        onto.extend(self.tracks.iter().enumerate().map(|(at, track)| match self.refused(at) {
            None => track.name.to_string(),
            Some(why) => format!("{} (refuses: {why})", track.name.as_str()),
        }));
        let new = self.target == 0;
        let starts = Start::offered(new);
        let selected = starts.iter().position(|start| *start == self.start).unwrap_or_default();
        let mut items = vec![
            Item::text(format!("Import {named}:"))
                .id(id("file"))
                .tone(Tone::Accent)
                .hover(format!("Where {named} goes: onto a track that holds such files, or a track of its own")),
            Item::choice(id("onto"), ONTO, onto, self.target)
                .hover(format!("The track {named} goes onto: a sound track of the session, or a new track of its own")),
            Item::choice(id("start"), START, starts.iter().map(|start| start.label(new)), selected).hover(start_hover(new)),
        ];
        if self.asks_time() {
            items.push(Item::slot(IMPORT_TIME, "Start time", TIME_WIDTH));
        }
        if self.files.len() > 1 || self.each {
            let hover = "On: each file is asked about on its own, the first first. Off: one answer places all of them";
            items.push(Item::toggle(id("each"), EACH_FILE, self.each).hover(hover));
        }
        let import = Item::button(id("import"), IMPORT).hover(format!("Read {named} into the session where the choices say"));
        items.push(match self.blocked() {
            Some(why) => import.disabled_because(why),
            None => import,
        });
        items.push(Item::button(id("skip"), DONT_IMPORT).hover(format!("Leave {named} unread")));
        items
    }

    /// The field of the time typed in.
    pub(super) fn time_ui(&mut self, ui: &mut Ui) {
        let field = TextEdit::singleline(&mut self.typed).hint_text("hh:mm:ss.mmm").desired_width(TIME_WIDTH);
        let response = ui.add(field).on_hover_text(
            "The session time the file starts at, as the ruler reads it: hours, minutes, seconds and thousandths; a \
             minus before the session's start",
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, TIME_FIELD));
    }

    /// Takes the choice of option `index` in `id`; returns whether `id` was a choice of its.
    pub(super) fn choose(&mut self, id: &str, index: Index<Entry, u8>) -> bool {
        let index = usize::from(index.get());
        if id == format!("{PREFIX}{}.onto", self.key) {
            if index <= self.tracks.len() {
                self.target = index;
                if !Start::offered(index == 0).contains(&self.start) {
                    self.start = Start::FileTime;
                }
            }
            return true;
        }
        if id == format!("{PREFIX}{}.start", self.key) {
            if let Some(start) = Start::offered(self.target == 0).get(index) {
                self.start = *start;
            }
            return true;
        }
        false
    }

    /// The answer `clicked` gives, when it is one of the question's controls and the choices can be followed; the
    /// files it answers leave the question.
    pub(super) fn answer(&mut self, clicked: &str) -> Option<Answer> {
        let what = clicked.strip_prefix(&format!("{PREFIX}{}.", self.key))?;
        match what {
            "import" => {
                let how = self.how().ok()?;
                Some(Answer::Import(how, self.take_asked()))
            }
            "skip" => {
                self.take_asked();
                Some(Answer::Nothing)
            }
            "each" => {
                self.each = !self.each;
                Some(Answer::Nothing)
            }
            _ => None,
        }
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
        let at = || parse(&self.typed).ok_or_else(|| format!("\"{}\" is no time: type it as hh:mm:ss.mmm", self.typed.trim()));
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

    /// The name of the files asked about now, for the bar's words.
    fn named(&self) -> String {
        match self.asked() {
            [(one, _)] => super::name(one),
            files => format!("{} files", files.len()),
        }
    }
}

/// The tooltip of the choice of the start, on a new track or on one of the session.
fn start_hover(new: bool) -> &'static str {
    if new {
        "Where the new track starts: at the time the file's header says (a Broadcast WAV's bext), else now; or at a \
         time typed in"
    } else {
        "Where on the track the file starts: right after the last file on it, at the time the file says it was made \
         (its header, else its modified time), or at a time typed in"
    }
}

/// The session time `text` names as the ruler reads it: `[-]h:mm:ss[.fff]`, `m:ss[.fff]` or seconds `s[.fff]`.
fn parse(text: &str) -> Option<SessionTime> {
    const NANOS: i64 = 1_000_000_000;
    let text = text.trim();
    let (sign, text) = text.strip_prefix('-').map_or((1, text), |rest| (-1, rest));
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if frac.len() > 9 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let frac: i64 = format!("{frac:0<9}").parse().ok()?;
    let mut secs: i64 = 0;
    let parts: Vec<&str> = whole.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        secs = secs.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    let nanos = secs.checked_mul(NANOS)?.checked_add(frac)?.checked_mul(sign)?;
    Some(SessionTime::new(Nanos::new(nanos)))
}

#[cfg(test)]
mod tests {
    use super::{Answer, How, Index, Picked, Question, parse};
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
        let track = TrackRef {
            run: RunId { record: [1; 16], nonce },
            track: TrackId(nonce),
        };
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
    fn a_time_reads_as_the_ruler_writes_it() {
        assert_eq!(parse("00:00:05.250"), Some(at(5_250_000_000)));
        assert_eq!(parse("1:02:03"), Some(at(3_723_000_000_000)));
        assert_eq!(parse("2:30"), Some(at(150_000_000_000)));
        assert_eq!(parse(" 7.5 "), Some(at(7_500_000_000)));
        assert_eq!(parse("-00:00:01.000"), Some(at(-1_000_000_000)));
        for bad in ["", "a", "1:2:3:4", "1.2.3", "::", "1.1234567890"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn it_starts_appended_on_the_first_track_that_takes_the_file() {
        let tracks = vec![track(1, "stereo.wav", Some(STEREO)), track(2, "a.wav", None)];
        let mut question = Question::new(0, vec![picked("b.wav", tracks)]);
        assert_eq!(question.typed, "00:00:02.000", "the time offered is the track's end");
        let Some(Answer::Import(how, files)) = question.answer("open.import.0.import") else {
            panic!("Import answers")
        };
        assert_eq!(how, How::Onto(track(2, "a.wav", None).track, OntoStart::Append));
        assert_eq!(files, [PathBuf::from("b.wav")]);
        assert!(question.is_answered());
    }

    #[test]
    fn a_refusing_track_or_a_bad_time_blocks_import_a_new_track_offers_no_append() {
        let mut question = Question::new(3, vec![picked("b.wav", vec![track(1, "stereo.wav", Some(STEREO))])]);
        assert!(question.choose("open.import.3.onto", Index::new(1)));
        assert!(question.blocked().is_some_and(|why| why.contains("refuses")), "{:?}", question.blocked());
        assert_eq!(question.answer("open.import.3.import"), None);
        assert!(question.choose("open.import.3.onto", Index::new(0)));
        assert!(question.choose("open.import.3.start", Index::new(1)), "At time, second on a new track");
        question.typed = "soon".to_owned();
        assert!(question.blocked().is_some_and(|why| why.contains("no time")));
        question.typed = "0:05".to_owned();
        assert_eq!(question.answer("open.import.2.skip"), None, "an older question's");
        assert_eq!(
            question.answer("open.import.3.import"),
            Some(Answer::Import(How::New(Some(at(5_000_000_000))), files(&["b.wav"])))
        );
    }

    #[test]
    fn several_files_take_one_answer_or_one_each() {
        let fits = || vec![track(1, "a.wav", None)];
        let refuses = vec![track(1, "a.wav", Some(STEREO))];
        let all = || vec![picked("b.wav", fits()), picked("c.wav", refuses.clone()), picked("d.wav", fits())];
        let mut question = Question::new(0, all());
        assert_eq!(question.target, 0, "one file refuses the track: all go onto new tracks");
        assert_eq!(
            question.answer("open.import.0.import"),
            Some(Answer::Import(How::New(None), files(&["b.wav", "c.wav", "d.wav"])))
        );
        assert!(question.is_answered());

        let mut question = Question::new(1, all());
        assert_eq!(question.answer("open.import.1.each"), Some(Answer::Nothing));
        assert!(question.choose("open.import.1.onto", Index::new(1)));
        assert!(question.choose("open.import.1.start", Index::new(0)), "Append, first on a track");
        let onto = How::Onto(fits()[0].track, OntoStart::Append);
        assert_eq!(question.answer("open.import.1.import"), Some(Answer::Import(onto, files(&["b.wav"]))));
        assert!(question.blocked().is_some_and(|why| why.contains("c.wav")), "c.wav alone refuses the track");
        assert_eq!(question.answer("open.import.1.skip"), Some(Answer::Nothing));
        assert_eq!(question.answer("open.import.1.import"), Some(Answer::Import(onto, files(&["d.wav"]))));
        assert!(question.is_answered());
    }
}
