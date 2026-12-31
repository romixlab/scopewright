//! What a lane is called where the timeline's own head does not say it, and a span of time in words.

use sw_api_types::TrackId;
use sw_capture::Captures;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::TickSpan;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::eventfull_store::{Catalogue, Store};

/// The name on the head of the lane of `track`, else its number.
pub(crate) fn lane_name(captures: &Captures, track: TrackId) -> String {
    captures.lane_name(track).unwrap_or_else(|| number(track))
}

/// [lane_name] for who holds `store` alone: reads all its lanes. The analyses need it, which the web build has not.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn lane_name_in(store: &Store, track: TrackId) -> String {
    let mut lanes = Catalogue::new();
    let read = lanes.refresh(store, &[]).is_ok();
    let named = lanes.tracks().get(track).filter(|_| read);
    named.map_or_else(|| number(track), |lane| lane.display.clone())
}

fn number(track: TrackId) -> String {
    format!("track {:#x}", track.0)
}

/// `span` in seconds of session time, "3.00–5.00 s", to about a hundredth of its length.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn times_words(span: TickSpan) -> String {
    #[expect(clippy::cast_precision_loss, reason = "shown to a hundredth of the span")]
    let seconds = |ticks: i64| ticks as f64 / 1e9;
    let length = span.len().map_or(1.0, |len| seconds(len.0));
    let decimals = (1..9usize).find(|&d| length * 10f64.powf(d as f64) >= 100.0).unwrap_or(9);
    format!("{:.decimals$}–{:.decimals$} s", seconds(span.start().0), seconds(span.end().0))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::times_words;
    use sw_capture::{Tick, TickSpan};

    #[test]
    fn times_are_told_to_about_a_hundredth_of_the_span() {
        let words = |from: i64, to: i64| times_words(TickSpan::new(Tick(from), Tick(to)).expect("in order"));
        assert_eq!(words(3_000_000_000, 13_000_000_000), "3.0–13.0 s");
        assert_eq!(words(3_000_000_000, 5_000_000_000), "3.00–5.00 s");
        assert_eq!(words(3_000_000_000, 3_001_000_000), "3.00000–3.00100 s");
    }
}
