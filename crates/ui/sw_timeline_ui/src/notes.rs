//! The host's notes on the timeline's lanes: where a tape is estimated to lie (PLAT-19), what a sound file said of
//! itself (FILE-6), and what dates its run (FILE-13).

use eventfull_timeline::widget::{LaneNote, LaneNotes};
use std::sync::Arc;
use sw_api::sw_session_api::{FileTimeSource, RunDate};
use sw_api_types::RunId;
use sw_capture::ClockKey;
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;

/// The row of a sound run's info window that says what dates it.
const DATE_ROW: &str = "Date";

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

/// What the lane of a track of a run a sound file was read onto says of it: a sound of its file's format, with what
/// the file said of itself (FILE-6) and what dates the run, `dated` (FILE-13); nothing for a track of any other run,
/// or one `store` cannot describe.
fn sound_note(store: &Store, (run, dated): (RunId, Option<RunDate>)) -> Option<LaneNote> {
    let described = store.described(run).ok()?;
    let source = sw_sound::source_of(described.run.as_ref()?)?;
    let text = sw_sound::source_text(&source);
    let mut file = text.file;
    file.push((DATE_ROW.to_owned(), date_text(dated)));
    let groups = vec![("File".to_owned(), file), ("Tags".to_owned(), text.tags)];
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
/// sound file said of itself and what dates its run.
pub(crate) fn lane_notes(store: Arc<Store>, commands: Commands) -> LaneNotes {
    Box::new(move |facts| {
        let sound = sound_note(&store, (facts.run, commands.run_date(facts.run)));
        match (sound, estimated_note(facts.clock)) {
            (Some(sound), Some(estimated)) => Some(LaneNote { text: estimated.text, ..sound }),
            (sound, estimated) => sound.or(estimated),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{date_text, estimated_note};
    use sw_api::sw_session_api::{FileTimeSource, RunDate};
    use sw_capture::Tick;
    use sw_session_clock::{HOST_CLOCK, SessionClock};

    #[test]
    fn only_a_track_of_a_project_saved_before_clocks_says_its_place_is_estimated() {
        let note = estimated_note(HOST_CLOCK).expect("a note on the old host clock");
        assert!(note.summary().starts_with("Place estimated"), "{}", note.summary());
        assert_eq!(estimated_note(SessionClock::new([1; 16], Tick(0)).key()), None, "a session's own clock");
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
