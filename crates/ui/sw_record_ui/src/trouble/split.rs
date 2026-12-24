//! What the panel says of a recording that went on with new tracks (REC-19).

use super::Line;
use sw_api::sw_session_api::InputRecording;
use ve_theme::Tone;

/// The line of `recording`; `None` for one that is on the same tracks from its start.
pub(super) fn line(recording: &InputRecording) -> Option<Line> {
    recording.is_split.then(|| Line {
        tone: Tone::Warn,
        text: "Goes on with new tracks: the device is another one, or its rate, channels or bits differ.".to_owned(),
        help: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::recording;
    use super::*;

    #[test]
    fn a_recording_that_went_on_with_new_tracks_says_so() {
        let whole = recording(187, 0, 0);
        assert!(line(&whole).is_none());
        let told = line(&InputRecording { is_split: true, ..whole }).expect("a line");
        assert!(told.text.starts_with("Goes on with new tracks:"));
    }
}
