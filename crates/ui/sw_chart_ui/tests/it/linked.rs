//! The link of a chart with the timeline, both ways.

use crate::bench::{Bench, SIZE, click, point, settle};
use egui::pos2;
use egui_kittest::kittest::Queryable as _;
use eventfull_core::ItemRef;
use eventfull_view::Selection;
use sw_capture::{Tick, TickSpan};
use sw_chart_tracks::{ChartKind, Spec};
use sw_chart_ui::ChartWidget;

fn span(from: i64, to: i64) -> TickSpan {
    TickSpan::new(Tick(from), Tick(to)).expect("in order")
}

#[test]
fn a_click_on_a_mark_selects_the_item_it_pointed_at() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    let mut hovered = None;
    for step in 0..60 {
        let at = pos2(SIZE.x * 0.55, SIZE.y * (0.25 + 0.01 * f32::from(step as u8)));
        point(&mut h, at);
        if let Some(hover) = bench.shared(&h).hover {
            hovered = Some((at, hover.item));
            break;
        }
    }
    let (at, item) = hovered.expect("an arrow under the pointer tells its item");
    assert_eq!(item.track, bench.track().track);
    click(&mut h, at);
    assert_eq!(bench.shared(&h).selection.items(), [item]);
    point(&mut h, pos2(1.0, 1.0));
    assert_eq!(bench.shared(&h).hover, None, "it takes its hover back");
}

#[test]
fn a_span_selected_on_the_timeline_is_the_span_of_the_chart_until_the_whole_is_asked_for() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    let messages = |h: &egui_kittest::Harness<'_, crate::bench::Window>| h.state().tile.figure().expect("a chart").read["messages"].clone();
    assert_eq!(messages(&h), 12);
    let part = span(2_000_000, 6_000_000);
    bench
        .context(&h)
        .update(|shared| shared.selection = Selection::range_on(part, [bench.track().track]))
        .expect("selected");
    settle(&mut h);
    assert_eq!((h.state().tile.spec().expect("a chart").span, messages(&h)), (Some(part), 4.into()));

    let item = ItemRef { run: bench.track().run, track: bench.track().track, ordinal: 3 };
    bench.context(&h).update(|shared| shared.selection = Selection::item(item)).expect("selected");
    settle(&mut h);
    assert_eq!(messages(&h), 4, "an item selected leaves the span");

    h.get_by_label("Whole recording").click();
    settle(&mut h);
    assert_eq!(messages(&h), 12);
}

#[test]
fn a_chart_that_is_not_linked_stays_as_it_is() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    h.get_by_label("Linked").click();
    settle(&mut h);
    let part = span(2_000_000, 6_000_000);
    bench
        .context(&h)
        .update(|shared| shared.selection = Selection::range_on(part, [bench.track().track]))
        .expect("selected");
    settle(&mut h);
    let spec = h.state().tile.spec().expect("a chart");
    assert_eq!((spec.linked, spec.span), (false, None));
}

#[test]
fn a_span_on_other_lanes_is_not_this_charts() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    let other = sw_api_types::TrackId(bench.track().track.0 ^ 1);
    let selection = Selection::range_on(span(0, 1_000_000), [other]);
    bench.context(&h).update(|shared| shared.selection = selection).expect("selected");
    settle(&mut h);
    assert_eq!(h.state().tile.spec().expect("a chart").span, None);
}
