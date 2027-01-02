//! The host's notes on the timeline's lanes: where a tape is estimated to lie (PLAT-19), what a sound file said of
//! itself (FILE-6), and what dates its run (FILE-13).

use eventfull_timeline::widget::{LaneNote, LaneNotes};
use std::sync::Arc;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_session_api::{FileTimeSource, RunDate};
use sw_api_types::RunId;
use sw_capture::ClockKey;
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;

/// The row of a file run's info window that says what dates it.
const DATE_ROW: &str = "Date";
/// The row that says when its file was made, wherever the run stands.
const MADE_ROW: &str = "Made";
/// The row that names its file.
const NAME_ROW: &str = "Name";
/// The heading of what a run's file says.
const FILE_GROUP: &str = "File";

/// What says when a file was made, and the doubt a person should have about it.
pub(crate) fn source(source: FileTimeSource) -> (&'static str, &'static str) {
    const NONE: &str = "";
    match source {
        FileTimeSource::Bext => ("its bext origination date", NONE),
        FileTimeSource::ListInfo => ("its LIST INFO creation date", " A date without a time is midnight."),
        FileTimeSource::FlacTag => ("its FLAC DATE tag", " A date without a time is midnight."),
        FileTimeSource::Modified => ("the time it was last modified", " It may be wrong: a copy or an edit of the file changes it."),
        FileTimeSource::Packets => ("the times of its packets", NONE),
        FileTimeSource::CanLog => ("the times of its frames", NONE),
        FileTimeSource::Mcap => ("the times of its messages", NONE),
        FileTimeSource::Unknown(_) => ("a source this app does not know", NONE),
    }
}

/// What the info window of a file's run says dates it, from `dated` (FILE-13).
pub(crate) fn date_text(dated: Option<RunDate>) -> String {
    match dated {
        Some(RunDate::File(file)) => {
            let (said, doubt) = source(file);
            format!("It stands at the time {said} says.{doubt}")
        }
        Some(RunDate::Device) => "It stands at the time it was recorded.".to_owned(),
        Some(RunDate::Unknown(_)) => "It stands at a time a source this app does not know says.".to_owned(),
        None => "Undated: it stands where it was placed, which says nothing of when the file was made.".to_owned(),
    }
}

/// What says when the file of a run was made, and whether the run stands there, which `dated` says (FILE-13): a moved file
/// still tells its own date.
fn made_text((at, file): (Nanos<i64>, FileTimeSource), dated: Option<RunDate>) -> String {
    let (said, doubt) = source(file);
    let moved = if dated.is_none() {
        " The file was moved away from there."
    } else {
        ""
    };
    format!("{}, as {said} says.{doubt}{moved}", sw_panels::clock::day_and_time(at))
}

/// The rows that say when the file of a run was made, what dates the run.
fn date_rows(dated: Option<RunDate>, own: Option<(Nanos<i64>, FileTimeSource)>) -> Vec<(String, String)> {
    let made = own.map(|own| (MADE_ROW.to_owned(), made_text(own, dated)));
    core::iter::once((DATE_ROW.to_owned(), date_text(dated))).chain(made).collect()
}

/// What the lane of a track of a run a sound file was read onto says of it: a sound of its file's format, with what
/// the file said of itself (FILE-6) and `dates`, the rows of its date (FILE-13); nothing for a track of any other run,
/// or one `store` cannot describe.
fn sound_note(store: &Store, run: RunId, dates: &[(String, String)]) -> Option<LaneNote> {
    let described = store.described(run).ok()?;
    let source = sw_sound::source_of(described.run.as_ref()?)?;
    let text = sw_sound::source_text(&source);
    let mut file = text.file;
    file.extend_from_slice(dates);
    let groups = vec![(FILE_GROUP.to_owned(), file), ("Tags".to_owned(), text.tags)];
    Some(LaneNote { line: Some(text.line), groups, ..LaneNote::default() })
}

/// What the lane of a track on `clock` says of its place: estimated for a project saved before sessions had clocks of
/// their own (PLAT-19); nothing otherwise.
fn estimated_note(clock: ClockKey) -> Option<LaneNote> {
    sw_session_clock::is_estimated(clock).then(|| LaneNote {
        text: "Place estimated: the project was saved before sessions kept their start in UTC, so this tape is placed \
               by the file's time."
            .to_owned(),
        ..LaneNote::default()
    })
}

/// The host's notes on each lane of `store`, whose runs `commands` lists: where a tape is estimated to lie, what a
/// sound file said of itself, and for each run of a file what dates it and when the file was made.
pub(crate) fn lane_notes(store: Arc<Store>, commands: Commands) -> LaneNotes {
    Box::new(move |facts| {
        let file = commands.file_of(facts.run);
        let dates = date_rows(commands.run_date(facts.run), commands.run_own_date(facts.run));
        let of_file = || {
            let rows = core::iter::once((NAME_ROW.to_owned(), sw_panels::shown_name(&file?))).chain(dates.iter().cloned());
            Some(LaneNote {
                groups: vec![(FILE_GROUP.to_owned(), rows.collect())],
                ..LaneNote::default()
            })
        };
        let said = sound_note(&store, facts.run, &dates).or_else(of_file);
        match (said, estimated_note(facts.clock)) {
            (Some(said), Some(estimated)) => Some(LaneNote { text: estimated.text, ..said }),
            (said, estimated) => said.or(estimated),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{DATE_ROW, MADE_ROW, date_rows, date_text, estimated_note};
    use sw_api::sw_session_api::{FileTimeSource, RunDate};
    use sw_capture::Tick;
    use sw_session_clock::{HOST_CLOCK, SessionClock};
    use ww_si::Nanos;

    #[test]
    fn only_a_track_of_a_project_saved_before_clocks_says_its_place_is_estimated() {
        let note = estimated_note(HOST_CLOCK).expect("a note on the old host clock");
        assert!(note.summary().starts_with("Place estimated"), "{}", note.summary());
        assert_eq!(estimated_note(SessionClock::new([1; 16], Tick(0)).key()), None, "a session's own clock");
    }

    #[test]
    fn a_moved_file_still_says_when_it_was_made() {
        let own = Some((Nanos::new(1_798_293_780_000_000_000), FileTimeSource::Mcap));
        let rows = date_rows(None, own);
        let value = |name: &str| rows.iter().find(|(row, _)| row == name).map(|(_, value)| value.as_str());
        assert!(value(DATE_ROW).is_some_and(|date| date.starts_with("Undated")), "{rows:?}");
        let made = value(MADE_ROW).expect("when it was made");
        assert!(made.starts_with("26 Dec 2026, 14:03 UTC") && made.contains("moved away"), "{made}");
        let there = date_rows(Some(RunDate::File(FileTimeSource::Mcap)), own);
        assert!(there.iter().all(|(_, value)| !value.contains("moved away")), "{there:?}");
    }

    #[test]
    fn a_run_says_what_dates_it_and_a_modified_time_may_be_wrong() {
        let modified = date_text(Some(RunDate::File(FileTimeSource::Modified)));
        assert!(modified.contains("last modified") && modified.contains("may be wrong"), "{modified}");
        let bext = date_text(Some(RunDate::File(FileTimeSource::Bext)));
        assert!(bext.contains("bext") && !bext.contains("may be wrong"), "{bext}");
        assert!(date_text(None).starts_with("Undated"), "a run placed by hand");
    }
}
