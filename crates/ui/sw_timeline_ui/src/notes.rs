//! The host's notes on the timeline's lanes: where a tape is estimated to lie (PLAT-19), and what a sound file said
//! of itself (FILE-6).

use eventfull_timeline::widget::{LaneNote, LaneNotes};
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::eventfull_store::Store;

/// What the lane of a track of a run a sound file was read onto says of it: a sound of its file's format, with what
/// the file said of itself (FILE-6); nothing for a track of any other run, or one `store` cannot describe.
fn sound_note(store: &Store, run: RunId) -> Option<LaneNote> {
    let described = store.described(run).ok()?;
    let source = sw_sound::source_of(described.run.as_ref()?)?;
    let text = sw_sound::source_text(&source);
    let groups = vec![("File".to_owned(), text.file), ("Tags".to_owned(), text.tags)];
    Some(LaneNote { line: Some(text.line), groups, ..LaneNote::default() })
}

/// The host's notes on each lane of `store`: where a tape is estimated to lie, and what a sound file said of itself.
pub(crate) fn lane_notes(store: Arc<Store>) -> LaneNotes {
    Box::new(move |facts| {
        let sound = sound_note(&store, facts.run);
        match (sound, crate::estimated_note(facts.clock)) {
            (Some(sound), Some(estimated)) => Some(LaneNote { text: estimated.text, ..sound }),
            (sound, estimated) => sound.or(estimated),
        }
    })
}
