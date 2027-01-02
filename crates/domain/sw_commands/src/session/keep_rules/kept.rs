//! The stretches of a track that are kept past its newest part, as `session.keep_rules.kept` tells them.

use sw_api_types::eventfull_core::{KeptNowOwned, NamedByOwned};
use sw_api_types::{EntryRef, RunId, SessionTime, TimeRange, TrackId};
use sw_capture::eventfull_store::KeptSpanOf;
use sw_capture::{Captures, Tick, TickSpan};
use sw_session_api::{KEPT_LISTED_MAX, KeptByOwned, KeptStretchInfoOwned};
use sw_session_host::calls::cut;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The stretches of `track` kept in its newest run under a rule, the oldest first: [KEPT_LISTED_MAX] at most, of those that start at
/// `from` or later.
pub(super) fn listed(captures: &Captures, track: TrackId, from: Option<SessionTime>) -> Vec<KeptStretchInfoOwned> {
    let store = captures.store();
    let mut runs = sw_jobs::runs_over(store, track).into_iter().rev();
    let ruled = |run: &RunId| store.keep_rule((*run, track)).is_some() || !store.kept_spans((*run, track)).is_empty();
    let Some(run) = runs.find(ruled) else { return Vec::new() };
    let shift = captures.place_of(run).ok().flatten().map_or(0, |place| place.shift.0);
    let spans = store.kept_spans((run, track)).into_iter();
    let told = spans.filter_map(|kept| Some(info(&kept, &store.kept_stretch(kept.of)?, shift)));
    told.filter(|info| from.is_none_or(|from| info.range.start >= from)).take(KEPT_LISTED_MAX).collect()
}

/// The span `kept` of the stretch `of`, whose run's clock is `shift` behind session time.
fn info(kept: &KeptSpanOf, of: &KeptNowOwned, shift: i64) -> KeptStretchInfoOwned {
    KeptStretchInfoOwned {
        entry: EntryRef::Fact(kept.of),
        range: on_session(kept.span, shift),
        by: by(&of.by),
        actor: of.actor,
        item: of.item,
        why: of.why.as_deref().map(short),
    }
}

/// `span` in session time.
fn on_session(span: TickSpan, shift: i64) -> TimeRange {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0.saturating_add(shift)));
    TimeRange { start: at(span.start()), end: at(span.end()) }
}

fn by(by: &NamedByOwned) -> KeptByOwned {
    match by {
        NamedByOwned::Hand => KeptByOwned::Hand,
        NamedByOwned::Judge(name) => KeptByOwned::Decoder(short(name)),
        NamedByOwned::Trigger(name) => KeptByOwned::Trigger(short(name)),
        NamedByOwned::Others => KeptByOwned::Others,
        NamedByOwned::Unknown(other) => KeptByOwned::Unknown(*other),
    }
}

/// The start of `text` that an answer has room for.
fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to the room there is")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ActorId;
    use sw_api_types::eventfull_core::FactRef;
    use sw_session_api::KEEP_WHY_MAX;

    #[test]
    fn a_kept_stretch_says_what_asked_for_it_in_session_time() {
        let of = FactRef { run: RunId { record: [1; 16], nonce: 1 }, ordinal: 7 };
        let kept = KeptSpanOf { of, span: TickSpan::new(Tick(100), Tick(200)).expect("ordered") };
        let state = KeptNowOwned {
            actor: ActorId(0),
            wall: Tick(0),
            held: true,
            spans: Vec::new(),
            by: NamedByOwned::Judge("decoder-1 UART".to_owned()),
            item: None,
            why: Some("x".repeat(300)),
        };
        let told = info(&kept, &state, 1_000);
        assert_eq!((told.range.start.raw(), told.range.end.raw()), (1_100, 1_200));
        assert!(matches!(&told.by, KeptByOwned::Decoder(name) if name.as_str() == "decoder-1 UART"), "{told:?}");
        assert_eq!(told.why.map(|why| why.len()), Some(KEEP_WHY_MAX), "a reason of any length is cut");
        assert_eq!(told.entry, EntryRef::Fact(of));
    }
}
