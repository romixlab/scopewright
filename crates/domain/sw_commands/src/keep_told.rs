//! What a person is told of the keep rules at work (REC-27): a decoder that is behind by half of what may wait for it, and what came of
//! one behind by all of it. The keeper of a session ([crate::memory]) looks at each change of its store.

use crate::Commands;
use crate::state::Session;
use std::sync::Mutex;
use sw_api_types::SessionId;
use sw_capture::Captures;
use sw_capture::eventfull_store::{JudgeNotice, JudgeNoticeWhat};
use sw_session::Stopped;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use ww_si::Secs;

/// Most texts of a session that wait for the app to show them; past them the oldest goes: the state of a rule still says it.
const TOLD_MAX: usize = 32;
/// The bytes of a MiB.
const MIB: u64 = 1 << 20;

/// What a session has to tell of its keep rules and no window showed yet.
#[derive(Debug, Default)]
pub(crate) struct KeepTold(Mutex<Vec<String>>);

impl KeepTold {
    fn put(&self, text: String) {
        let mut told = locked(&self.0);
        if told.len() >= TOLD_MAX {
            told.remove(0);
        }
        told.push(text);
    }

    fn take(&self) -> Vec<String> {
        core::mem::take(&mut *locked(&self.0))
    }
}

/// What the keeper of a session last found of its store.
#[derive(Debug, Default)]
pub(crate) struct Fill {
    /// When the store is expected to hold its RAM limit, as last forecast: within the setting `session.memory_warn` alone
    /// ([sw_session_host::fill]).
    pub(crate) full_in: Mutex<Option<Secs<u32>>>,
    /// What the keep rules have to tell the person.
    pub(crate) keep_told: KeepTold,
}

/// Tells of the decoders that `captures`, the store of `session`, waits for, and stops the recording where a rule says so.
pub(crate) fn look(session: &Session, captures: &Captures) {
    let notices = captures.store().take_judge_notices();
    if notices.is_empty() {
        return;
    }
    for notice in &notices {
        if notice.what == JudgeNoticeWhat::Stopped {
            let now = session.clock.now();
            session.change_tapes(|tapes| {
                // a rule of an older run, which its decoder still reads, stops nothing
                if tapes.recording().is_some_and(|(at, _)| at.run == notice.run) {
                    tapes.stop_recording_for(now, Stopped::ReaderHung);
                }
            });
        }
        session.fill.keep_told.put(text(&label(captures, notice), notice));
    }
    session.note(ChangeKind::Storage);
}

/// What the track of `notice` is called.
fn label(captures: &Captures, notice: &JudgeNotice) -> String {
    let described = captures.store().described(notice.run).ok();
    let label = described.and_then(|described| described.track_by_id(notice.track).map(|def| def.label.clone()));
    label.unwrap_or_else(|| "a track".to_owned())
}

/// `notice` as a sentence about the track called `track`.
fn text(track: &str, notice: &JudgeNotice) -> String {
    let who = if notice.judges.is_empty() {
        "a decoder".to_owned()
    } else {
        notice.judges.join(", ")
    };
    let (waiting, max) = (notice.waiting.get() / MIB, notice.wait_max.get() / MIB);
    match notice.what {
        JudgeNoticeWhat::HalfWaits => format!("{who} is behind: {waiting} of {max} MiB of {track} wait for it"),
        JudgeNoticeWhat::Unjudged => format!("{who} is too far behind: the oldest data of {track} goes before it was read"),
        JudgeNoticeWhat::Stopped => format!("The recording stopped: {who} is behind by all {max} MiB that {track} may wait"),
    }
}

impl Commands {
    /// What the keep rules of the open projects have to tell the person since the last call, oldest first; the app shows it as toasts.
    pub fn take_keep_told(&self) -> Vec<(SessionId, String)> {
        let sessions = self.process.sessions();
        sessions
            .iter()
            .flat_map(|session| session.fill.keep_told.take().into_iter().map(|text| (session.id, text)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RunId, TrackId};
    use ww_si::exact_units::Bytes;

    #[test]
    fn a_decoder_behind_is_told_with_its_track() {
        let notice = |what| JudgeNotice {
            run: RunId { record: [1; 16], nonce: 1 },
            track: TrackId(7),
            judges: vec!["decoder-1 UART".to_owned()],
            waiting: Bytes::new(32 * MIB),
            wait_max: Bytes::new(64 * MIB),
            what,
        };
        let told =
            [JudgeNoticeWhat::HalfWaits, JudgeNoticeWhat::Unjudged, JudgeNoticeWhat::Stopped].map(|what| text("lines", &notice(what)));
        assert_eq!(
            told,
            [
                "decoder-1 UART is behind: 32 of 64 MiB of lines wait for it",
                "decoder-1 UART is too far behind: the oldest data of lines goes before it was read",
                "The recording stopped: decoder-1 UART is behind by all 64 MiB that lines may wait",
            ]
        );
    }

    #[test]
    fn what_no_window_shows_is_bounded() {
        let told = KeepTold::default();
        for n in 0..=TOLD_MAX {
            told.put(n.to_string());
        }
        let taken = told.take();
        assert_eq!((taken.len(), taken.first().map(String::as_str)), (TOLD_MAX, Some("1")));
        assert!(told.take().is_empty());
    }
}
