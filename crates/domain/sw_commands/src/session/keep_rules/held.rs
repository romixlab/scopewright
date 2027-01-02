//! What a track with a keep rule holds now, and what went of it.

use sw_api_types::{RunId, SessionTime, TrackId};
use sw_capture::eventfull_store::{JudgeMark, KeepNow};
use sw_capture::{Captures, ClockPlace};
use sw_session_api::{KEEP_READER_MAX, KEEP_READERS_MAX, KeepHeldOwned, KeepReaderOwned};
use sw_session_host::calls::cut;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// What the newest run of `captures` that has `track` in pieces of its own holds of it; `None` when none is open for writing any more.
pub(super) fn newest(captures: &Captures, track: TrackId) -> Option<KeepHeldOwned> {
    let store = captures.store();
    let runs = captures.keeps().runs_of(track).into_iter().rev();
    let (run, now) = runs.filter_map(|run| Some((run, store.keep_now((run, track))?))).next()?;
    Some(held(captures, (run, track), &now))
}

fn held(captures: &Captures, (run, track): (RunId, TrackId), now: &KeepNow) -> KeepHeldOwned {
    let store = captures.store();
    let dropped = store.dropped_by_rules(run, track).iter().map(|hole| hole.bytes.get()).fold(0, u64::saturating_add);
    let (stretches, not_kept) = store.run_state(run).map_or((0, 0), |state| {
        let asked = state.keep.not_kept.get(&track).into_iter().flatten();
        (state.keep.held_by(track).count(), asked.map(|count| count.count).fold(0, u64::saturating_add))
    });
    let place = captures.place_of(run).ok().flatten().map_or(ClockPlace::SESSION, |place| place.at);
    let waits = now.waiting.get() > 0;
    let readers = now.judges.iter().take(KEEP_READERS_MAX).enumerate();
    let readers = readers.map(|(at, judge)| reader(judge, (place, waits && at == 0))).collect();
    KeepHeldOwned {
        run,
        newest: Count::new(now.window.get()),
        waiting: Count::new(now.waiting.get()),
        kept: Count::new(now.kept.get()),
        stretches: Count::new(u32::try_from(stretches).unwrap_or(u32::MAX)),
        before_rule: Count::new(now.without_rule.get()),
        dropped: Count::new(dropped),
        unread: Count::new(now.unjudged.get()),
        not_kept: Count::new(not_kept),
        readers: MaxLen::new(readers).expect("at most KEEP_READERS_MAX"),
        is_stopped: now.is_stopped,
        writes_window: captures.keeps().writes_window((run, track)),
    }
}

/// `judge` as a reader, its ticks of a clock at `place` on the session's.
fn reader(judge: &JudgeMark, (place, holds): (ClockPlace, bool)) -> KeepReaderOwned {
    KeepReaderOwned {
        name: MaxLen::new(cut(&judge.name, KEEP_READER_MAX).to_owned()).expect("cut to KEEP_READER_MAX"),
        read_to: judge.mark.map(|mark| SessionTime::new(Nanos::new(place.to_session(mark).0))),
        holds,
        is_lost: judge.is_lost,
    }
}
