//! The question File, Import asks: its defaults, its choices and what each answers.

use super::{Answer, How, Moved, Picked, Placing, Question, Start, widening_text};
use std::path::PathBuf;
use sw_api::sw_api_types::ww_si::Count;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_api::sw_session_api::{FileTime, FileTimeSource, OntoStart, OntoTrackOwned, SampleType, SessionError, Widening};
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
        widens: None,
    }
}

fn picked(file: &str, tracks: Vec<OntoTrackOwned>) -> Picked {
    Picked { file: PathBuf::from(file), tracks, time: None }
}

/// `file`, which says it was made at `nanos` on the session's clock as `source` says.
fn dated(file: &str, tracks: Vec<OntoTrackOwned>, (nanos, source): (i64, FileTimeSource)) -> Picked {
    Picked {
        time: Some(FileTime { at: at(nanos), source }),
        ..picked(file, tracks)
    }
}

fn files(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

/// The answer that imports `names` as `how` says, anchoring nothing.
fn import(how: How, names: &[&str]) -> Answer {
    Answer::Import { how, files: files(names), anchor: None }
}

/// 2026-12-17 00:00:00 UTC after the Unix epoch.
const ZERO: Nanos<i64> = Nanos::new(1_797_465_600_000_000_000);

/// A session holding a dated run that ends at 10 s, its cursor at 4 s.
fn dated_session() -> Placing {
    Placing {
        dated: true,
        undated: Vec::new(),
        end: Some(at(10_000_000_000)),
        cursor: Some(at(4_000_000_000)),
        zero: ZERO,
    }
}

#[test]
fn it_starts_appended_on_the_first_track_that_takes_the_file() {
    let tracks = vec![track(1, "stereo.wav", Some(STEREO)), track(2, "a.wav", None)];
    let mut question = Question::new(0, vec![picked("b.wav", tracks)], Placing::default());
    assert_eq!(question.typed, "00:00:02.000", "the time offered is the track's end");
    let onto = How::Onto(track(2, "a.wav", None).track, OntoStart::Append);
    assert_eq!(question.import(), Some(import(onto, &["b.wav"])));
    assert!(question.is_answered());
}

#[test]
fn a_refusing_track_or_a_bad_time_blocks_import_an_empty_session_offers_no_append() {
    let picked = vec![picked("b.wav", vec![track(1, "stereo.wav", Some(STEREO))])];
    let mut question = Question::new(3, picked, Placing::default());
    question.choose_target(1);
    assert!(question.blocked().is_some_and(|why| why.contains("refuses")), "{:?}", question.blocked());
    assert_eq!(question.import(), None);
    question.choose_target(0);
    assert_eq!(question.start, Some(Start::FileTime), "no end to append to");
    question.start = Some(Start::At);
    question.typed = "soon".to_owned();
    assert!(question.blocked().is_some_and(|why| why.contains("no time")));
    question.typed = "0:05".to_owned();
    assert_eq!(question.import(), Some(import(How::New(Some(at(5_000_000_000))), &["b.wav"])));
}

#[test]
fn several_files_take_one_answer_or_one_each() {
    let fits = || vec![track(1, "a.wav", None)];
    let refuses = vec![track(1, "a.wav", Some(STEREO))];
    let all = || vec![picked("b.wav", fits()), picked("c.wav", refuses.clone()), picked("d.wav", fits())];
    let mut question = Question::new(0, all(), Placing::default());
    assert_eq!(question.target, 0, "one file refuses the track: all go onto new tracks");
    assert_eq!(question.import(), Some(import(How::New(None), &["b.wav", "c.wav", "d.wav"])));
    assert!(question.is_answered());

    let mut question = Question::new(1, all(), Placing::default());
    question.each = true;
    question.choose_target(1);
    question.start = Some(Start::Append);
    let onto = How::Onto(fits()[0].track, OntoStart::Append);
    assert_eq!(question.import(), Some(import(onto, &["b.wav"])));
    assert!(question.blocked().is_some_and(|why| why.contains("c.wav")), "c.wav alone refuses the track");
    assert_eq!(question.skip(), Answer::Skip);
    assert_eq!(question.import(), Some(import(onto, &["d.wav"])));
    assert!(question.is_answered());
}

#[test]
fn a_track_a_file_widens_says_so_for_that_file_alone() {
    let widens = Widening {
        to: SampleType::Int32,
        runs: Count::new(2),
        bytes: Count::new(4 << 20),
    };
    let mut wider = track(1, "a.wav", None);
    wider.widens = Some(widens);
    let picked = vec![picked("b.wav", vec![wider]), picked("c.wav", vec![track(1, "a.wav", None)])];
    let mut question = Question::new(0, picked, Placing::default());
    let widening: Vec<_> = question.widenings(0).collect();
    assert_eq!(widening, [(&PathBuf::from("b.wav"), widens)], "b.wav alone widens the track");
    assert_eq!(widening_text(widens), "the track becomes 32-bit; its 2 earlier runs are rewritten (+4.0 MiB)");
    let one = Widening { runs: Count::new(1), ..widens };
    assert!(widening_text(one).contains("its earlier run is rewritten"), "{}", widening_text(one));
    question.each = true;
    assert_eq!(question.skip(), Answer::Skip);
    assert_eq!(question.widenings(0).count(), 0, "c.wav keeps the track's type");
}

#[test]
fn an_undated_file_into_a_dated_session_has_no_default_and_goes_where_picked() {
    let session = dated_session();
    let mut question = Question::new(0, vec![picked("b.wav", Vec::new())], session.clone());
    assert_eq!(question.start, None, "no default");
    assert!(
        question.blocked().is_some_and(|why| why.contains("Choose where b.wav starts")),
        "{:?}",
        question.blocked()
    );
    assert!(question.why_not(Start::FileTime).is_some_and(|why| why.contains("no header time")));
    assert_eq!(
        question.typed, "2026-12-17 00:00:10.000",
        "a dated session's field offers the date its last run ends"
    );

    question.start = Some(Start::Append);
    assert_eq!(question.how(), Ok(How::New(Some(at(10_000_000_000)))), "after the session's last run");
    question.start = Some(Start::Cursor);
    assert_eq!(question.how(), Ok(How::New(Some(at(4_000_000_000)))), "at the cursor");
    question.start = Some(Start::At);
    question.typed = "2026-12-17 00:01:00".to_owned();
    assert_eq!(question.how(), Ok(How::New(Some(at(60_000_000_000)))), "at the date typed");
    question.typed = "0:00:30".to_owned();
    assert_eq!(question.import(), Some(import(How::New(Some(at(30_000_000_000))), &["b.wav"])), "or a session time");

    let empty = Placing { end: None, cursor: None, ..session };
    let question = Question::new(1, vec![picked("b.wav", Vec::new())], empty);
    assert!(question.why_not(Start::Append).is_some_and(|why| why.contains("no run")));
    assert!(question.why_not(Start::Cursor).is_some_and(|why| why.contains("no cursor")));
}

#[test]
fn on_a_track_of_a_dated_session_a_dated_file_starts_at_its_date_an_undated_one_is_asked() {
    let a = || vec![track(1, "a.wav", None)];
    let onto = |start| How::Onto(track(1, "a.wav", None).track, start);
    let modified = (7_000_000_000, FileTimeSource::Modified);
    let mut question = Question::new(0, vec![dated("b.wav", a(), modified)], dated_session());
    assert_eq!(question.import(), Some(import(onto(OntoStart::FileTime), &["b.wav"])), "where it says it was made");

    let mut question = Question::new(1, vec![dated("b.wav", a(), modified), picked("c.wav", a())], dated_session());
    assert_eq!(question.start, None, "c.wav holds no date");
    assert!(question.why_not(Start::FileTime).is_some_and(|why| why == "c.wav holds no date"));
    question.start = Some(Start::Cursor);
    assert_eq!(question.import(), Some(import(onto(OntoStart::At(at(4_000_000_000))), &["b.wav", "c.wav"])));

    let mut question = Question::new(2, vec![dated("b.wav", a(), modified)], dated_session());
    question.choose_target(0);
    assert_eq!(question.start, None, "a modified time dates no file on a track of its own");
    let bext = (7_000_000_000, FileTimeSource::Bext);
    let mut question = Question::new(3, vec![dated("b.wav", a(), bext)], dated_session());
    question.choose_target(0);
    assert_eq!(question.import(), Some(import(How::New(None), &["b.wav"])), "its header dates it");
}

#[test]
fn the_first_dated_file_asks_whether_the_undated_runs_anchor_once() {
    let first = RunId { record: [2; 16], nonce: 1 };
    let session = Placing {
        undated: vec![first],
        end: Some(at(10_000_000_000)),
        zero: ZERO,
        ..Placing::default()
    };
    let bext = (3_600_000_000_000, FileTimeSource::Bext);
    let both = vec![dated("b.wav", Vec::new(), bext), dated("c.wav", Vec::new(), bext)];
    let mut question = Question::new(0, both, session.clone());
    question.each = true;
    question.start = Some(Start::Append);
    assert_eq!(question.blocked(), None, "after the last run dates nothing: the undated runs are not asked about");
    question.start = Some(Start::FileTime);
    assert!(
        question.blocked().is_some_and(|why| why.contains("anchored or kept apart")),
        "{:?}",
        question.blocked()
    );
    let anchor = question.anchor.as_mut().expect("asked");
    anchor.choose_anchor("2026-12-17 00:30:00");
    let moved = Moved { runs: vec![first], to: at(1_800_000_000_000) };
    let answer = Answer::Import {
        how: How::New(None),
        files: files(&["b.wav"]),
        anchor: Some(moved),
    };
    assert_eq!(question.import(), Some(answer), "anchored with the first answer");
    assert_eq!(question.import(), Some(import(How::New(None), &["c.wav"])), "and not asked again");

    let mut question = Question::new(1, vec![picked("d.wav", Vec::new())], session);
    assert!(question.anchor.is_none(), "an undated file asks nothing of the undated runs");
    assert_eq!(question.import(), Some(import(How::New(None), &["d.wav"])));
}
