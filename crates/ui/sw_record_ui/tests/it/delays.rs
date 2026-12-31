//! How far an input is behind, in its row (REC-26). The bench's clock is the PC's, so no test looks at the number.

use crate::{panel, power, until};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::sw_session_api::{Session as _, Sources as _};
use sw_record_testkit::Bench;
use sw_record_ui::RecordPanel;
use ww_si::Fixed;

/// Whether the panel shows a label with `text` in it.
fn shows(h: &Harness<'_, RecordPanel>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Whether the session records the delay of the power meter.
fn records_delay(bench: &Bench) -> bool {
    let recorded = block_on(bench.api.capture().recorded(&bench.api.cx())).expect("readable").into_inner();
    recorded.iter().any(|source| sw_capture::delay::is_track(source.path.as_str()))
}

#[test]
fn an_input_that_records_says_how_far_it_is_behind_and_records_that_as_a_track() {
    let bench = Bench::new();
    let input = bench.sources().into_iter().find(|source| source.source == power()).expect("listed");
    bench.record(vec![power()]);
    bench.power.plug().measure(Fixed::new(20));
    let delays = || block_on(bench.api.session().sources().delays(&bench.api.cx())).expect("the delays are told");
    bench.until("a sample is taken", |_| !delays().is_empty());

    let mut h = panel(&bench);
    until(&mut h, "the row has the number", |h| shows(h, " behind"));
    let (record, stop) = (
        format!("Record the delay of {}", input.name.as_str()),
        format!("Stop the delay of {}", input.name.as_str()),
    );
    h.get_by_label(&record).click_accesskit();
    until(&mut h, "the delay records", |_| records_delay(&bench));
    until(&mut h, "its button stops it", |h| h.query_by_label(&stop).is_some());
    assert!(!shows(&h, "how far behind"), "the track has no row of its own");
    h.get_by_label(&stop).click_accesskit();
    until(&mut h, "the delay stopped", |_| !records_delay(&bench));
}
