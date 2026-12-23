//! The camera's slow creep while a scene holds a view: it draws back a little all the while, so the picture never
//! stands still while the loop plays. A still picture reads as an app that hangs.

use sw_capture::{Tick, TickSpan};
use ww_si::Micros;

/// How much longer the span gets in a second, as a share of it: a whole word stays whole, its margins grow.
const CREEP_A_SECOND: f64 = 0.01;

/// How long after the timeline starts gliding to a fit the creep begins: past the glide's end.
pub(crate) const SETTLE: Micros<u32> = Micros::new(500_000);

/// `span`, a start and a length, `after` it began to hold: longer around its middle.
pub(crate) fn creep((start, length): (f64, f64), after: Micros<u32>) -> (f64, f64) {
    let more = length * CREEP_A_SECOND * f64::from(after.get()) / 1_000_000.0;
    (start - more / 2.0, length + more)
}

/// [creep] of `span`, on whole ticks.
pub(crate) fn creep_from(span: TickSpan, after: Micros<u32>) -> TickSpan {
    span_of(creep(parts_of(span), after))
}

/// `span` as a start and a length.
#[expect(clippy::cast_precision_loss, reason = "ticks of a scene, below 2^53")]
pub(crate) fn parts_of(span: TickSpan) -> (f64, f64) {
    (span.start().0 as f64, (span.end().0 - span.start().0) as f64)
}

/// The span of a start and a length, rounded to whole ticks, one at least.
#[expect(clippy::cast_possible_truncation, reason = "ticks of a scene, far inside an i64")]
pub(crate) fn span_of((start, length): (f64, f64)) -> TickSpan {
    let (from, to) = (start.round() as i64, (start + length).round() as i64);
    TickSpan::new(Tick(from), Tick(to.max(from + 1))).expect("a span longer than nothing")
}
