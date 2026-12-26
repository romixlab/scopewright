//! The link of a chart with the timeline, both ways.

use crate::bench::{Bench, DIPPED, SIZE, click, point, settle};
use egui::pos2;
use egui_kittest::kittest::Queryable as _;
use eventfull_core::ItemRef;
use eventfull_view::Selection;
use sw_capture::{Tick, TickSpan};
use sw_chart_tracks::{ChartKind, EyeMask, Hexagon, Spec};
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
fn a_click_on_a_hit_of_the_mask_selects_its_bit_and_leaves_the_span_of_the_chart() {
    let bench = Bench::data();
    let mut spec = Spec::new(ChartKind::Eye, bench.track());
    let hexagon = Hexagon { tips: [0.25, 0.75], flat: [0.4, 0.6], levels: [1.0, 2.3] };
    spec.settings.timing.mask = Some(EyeMask { hexagon: Some(hexagon), limits: None });
    let mut h = bench.window(ChartWidget::of(&spec));
    // the hit lies in the middle of the bit and of the levels; the pointer looks for it around there
    let around = (0..40).flat_map(|y| (0..30).map(move |x| pos2(SIZE.x * (0.35 + 0.01 * x as f32), SIZE.y * (0.25 + 0.015 * y as f32))));
    let on_hit = around.into_iter().find(|at| {
        point(&mut h, *at);
        bench.shared(&h).skim.is_some()
    });
    click(&mut h, on_hit.expect("a hit under the pointer tells its time"));
    let selected = bench.shared(&h).selection;
    let bit = selected.range().expect("a stretch of the lane");
    assert!((bit.start().0 - 1_000 * DIPPED as i64).abs() < 100, "{bit:?} is bit {DIPPED}");
    assert_eq!(selected.tracks(), Some(&[bench.track().track][..]));
    settle(&mut h);
    assert_eq!(h.state().tile.spec().expect("a chart").span, None, "the eye stays that of all bits");
}

#[test]
fn a_click_on_a_cell_of_a_waterfall_selects_the_time_of_its_row() {
    let bench = Bench::iq();
    let mut spec = Spec::new(ChartKind::Waterfall, bench.track());
    spec.settings.radio.points = Some(64);
    let mut h = bench.window(ChartWidget::of(&spec));
    let at = pos2(SIZE.x * 0.3, SIZE.y * 0.75);
    point(&mut h, at);
    let told = bench.shared(&h).skim.expect("the time of the row").at;
    click(&mut h, at);
    let selected = bench.shared(&h).selection;
    let row = selected.range().expect("a stretch of the lane");
    assert_eq!((row.start(), row.len().map(|len| len.0)), (told, Some(32_000)), "half a frame of 64 samples");
    settle(&mut h);
    assert_eq!(h.state().tile.spec().expect("a chart").span, None, "the waterfall stays that of all");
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
