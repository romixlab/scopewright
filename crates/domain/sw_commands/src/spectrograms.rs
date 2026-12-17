//! The session's spectrograms (TL-10): which sound track each is of, its settings, its job and its run.

use crate::jobs::Stop;
use sw_api_types::{LimitError, RunId, TrackId, TrackRef};
use sw_capture::Captures;
use sw_session_api::{JobId, SPECTROGRAMS_MAX, SessionError, SpectrogramSettings};
use wire_weaver::call::CallError;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A spectrogram of the session.
pub(crate) struct Entry {
    /// The sound track it is of.
    pub(crate) input: TrackRef,
    pub(crate) settings: SpectrogramSettings,
    pub(crate) job: JobId,
    /// The result's run.
    pub(crate) run: RunId,
    /// The result's grid track, once written.
    pub(crate) output: Option<TrackId>,
    /// The store it is in, and which of the session's stores that is: the session counts the stores it opened.
    pub(crate) captures: Captures,
    pub(crate) store: u64,
    /// The job's flag to stop while it computes; `None` once its run is closed, when the run is the list's to drop.
    pub(crate) computing: Option<Stop>,
}

/// The session's spectrograms, at most [SPECTROGRAMS_MAX], one per input track.
#[derive(Default)]
pub(crate) struct Spectrograms(pub(crate) Vec<Entry>);

impl Spectrograms {
    /// Where the spectrogram of `input` in store `store` is, `None` for a new one; the entries of other stores are
    /// forgotten. Refused when a new one finds the list full.
    pub(crate) fn room(&mut self, store: u64, input: TrackRef) -> Reply<Option<usize>> {
        self.0.retain(|entry| entry.store == store);
        let at = self.0.iter().position(|entry| entry.input == input);
        if at.is_none() && self.0.len() >= SPECTROGRAMS_MAX {
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: SPECTROGRAMS_MAX as u32 } }));
        }
        Ok(at)
    }

    /// Puts `entry` in place of the spectrogram of its input, and gives that one back.
    pub(crate) fn put(&mut self, entry: Entry) -> Reply<Option<Entry>> {
        let old = self.room(entry.store, entry.input)?.map(|at| self.0.remove(at));
        self.0.push(entry);
        Ok(old)
    }
}
