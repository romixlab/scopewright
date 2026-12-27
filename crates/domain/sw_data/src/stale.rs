//! Whether what an entry was made from changed since (DATA-7).

use crate::derive::{Shown, made_from, shown};
use eventfull_core::RunId;
use eventfull_store::Store;
use eventfull_time::{Tick, TickSpan};
use sw_items::derived_table::{DerivedShown, DerivedTableOwned};

/// Why the table with its cells in `run` may not be what its track would give now, in a sentence of the app; `None` where
/// nothing changed, or it was made from no track. It is still what it was.
#[must_use]
pub fn stale(store: &Store, run: RunId) -> Option<String> {
    let made = made_from(store, run)?;
    // a timeline that does not read says nothing of what changed
    let now = shown(store, made.track, asked(&made)).ok()?;
    let is_same = now.first == made.shown && now.left_out == made.shown_left_out;
    (!is_same).then(|| why(&made.shown, &now).to_owned())
}

/// The span asked for on the track's clock; `None` for all of the track.
fn asked(made: &DerivedTableOwned) -> Option<TickSpan> {
    let on_track = |at: i64| Tick(at.saturating_sub(made.shift.get()));
    let span = TickSpan::new(on_track(made.start.get()), on_track(made.end.get()));
    span.filter(|_| !made.is_whole)
}

/// What changed from the stretches `then` to those shown `now`.
fn why(then: &[DerivedShown], now: &Shown) -> &'static str {
    let has = |list: &[DerivedShown], run: RunId| list.iter().any(|one| one.run == run);
    let last = |list: &[DerivedShown]| list.iter().map(|one| one.last.get()).max();
    if now.first.is_empty() {
        "the recording it was made from is not on the timeline any more"
    } else if now.first.iter().any(|one| !has(then, one.run)) {
        "another recording shows on its track now"
    } else if last(&now.first) > last(then) {
        "the recording it was made from went on"
    } else {
        "its track shows other parts of the recording now"
    }
}
