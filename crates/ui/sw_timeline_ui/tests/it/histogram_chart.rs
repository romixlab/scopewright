//! The histogram on its chart (TL-19): the mean, the spread and percentiles of the values, the trace of the values beside
//! the bars on one axis, a bar that lights its events in every view and back, and the zoom from the keyboard. A picture of
//! each.

use crate::removed::{quantity, track, when};
use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::views::{beside, click, drag_across, histogram, shared};
use crate::{Side, State, harness_stepped, settle};
use egui::{Key, Modifiers, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_view::Highlight;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, Tapes as _};
use sw_api_types::TrackRef;
use sw_capture_api::{Capture as _, MadeItemOwned, MadeValueOwned, NewTracksOwned, TrackKind};
use sw_timeline_ui::{HistogramWidget, Puck, TimelinePanel, give_puck};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::SIExprOwned;
use ww_si::exact_units::Unit as _;
use ww_si::units::Volt;

/// The window: its right half has room for bars beside a trace.
const WIDE: [f32; 2] = [1500.0, 620.0];
/// Points of the track.
const POINTS: usize = 600;

/// The value of point `nth`, in volts: about 1.65 V, more of them near it than far from it, the same in every run.
fn volts(nth: usize) -> f64 {
    // the sum of four parts of a mixed number is near to a bell
    let mixed = (nth as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let sum: f64 = mixed
        .to_le_bytes()
        .chunks(2)
        .map(|part| f64::from(u16::from_le_bytes([part[0], part[1]])) / 65_536.0 - 0.5)
        .sum();
    0.05f64.mul_add(sum, 1.65)
}

/// The timeline over a track of [POINTS] points, 10 ms apart, and a histogram of them with or without their trace.
fn shown(trace: bool) -> (Harness<'static, State>, TestSession, TrackRef) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let served = commands.clone().served();
    let cx = CallContext::local();
    let points = block_on(async {
        let made = vec![track("rail", TrackKind::Points, None)];
        let new = NewTracksOwned { tape: None, tracks: MaxLen::new(made).expect("one") };
        let points = served.capture().create_tracks(&cx, new).await.expect("made")[0];
        let item = |nth: usize| MadeItemOwned {
            at: when(i64::try_from(nth).expect("few") * 10_000_000),
            end: None,
            value: MadeValueOwned::Quantity(quantity(volts(nth), SIExprOwned::from(Volt::EXPR))),
        };
        let items = MaxLen::new((0..POINTS).map(item).collect()).expect("a call's worth");
        served.capture().append(&cx, points, items).await.expect("written");
        let tapes = served.session().tapes().list(&cx).await.expect("listed");
        let run = sw_api_types::TapeRun { tape: tapes[0].tape, run: points.run };
        served.capture().finish(&cx, run).await.expect("finished");
        points
    });
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (WIDE, 1.0 / 60.0));
    settle(&mut h);
    beside(&mut h, Side::Histogram(Box::new(HistogramWidget::on(points).with_trace(trace))));
    assert_eq!(histogram(&h).error(), None);
    assert_eq!(histogram(&h).values(), POINTS);
    (h, commands, points)
}

/// The line over the bars.
fn head(h: &Harness<'_, State>) -> String {
    histogram(h).head().expect("a histogram")
}

/// Saves the picture `name` of the window.
fn picture(h: &mut Harness<'_, State>, name: &str) {
    h.run_steps(30);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

/// The middle of the bars.
fn middle(h: &Harness<'_, State>) -> Pos2 {
    histogram(h).plot_rect().expect("the bars were drawn").center()
}

/// How many events the views mark.
fn marked(h: &Harness<'_, State>, commands: &TestSession) -> Option<usize> {
    shared(h, commands).highlight.map(|highlight| highlight.ordinals().len())
}

#[test]
fn the_mean_the_spread_and_percentiles_stand_over_the_bars() {
    let (mut h, commands, _) = shown(false);
    let mean = (0..POINTS).map(volts).sum::<f64>() / POINTS as f64;
    let head_now = head(&h);
    assert!(head_now.contains(&format!("mean {mean:.3}")), "{head_now}");
    let apart = ((0..POINTS).map(|nth| (volts(nth) - mean).powi(2)).sum::<f64>() / POINTS as f64).sqrt() * 1e3;
    assert!(head_now.contains(&format!("\u{3c3} {apart:.1}")), "{apart} mV: {head_now}");
    picture(&mut h, "histogram_values");

    // a drag selects bins, a fit is over them, and a click off the bars ends it
    drag_across(&mut h);
    assert_eq!(marked(&h, &commands), Some(POINTS), "every event");
    h.get_by_label("Fit selection").click();
    h.run_steps(3);
    assert!(head(&h).contains("\u{3b1} = "), "{}", head(&h));
    picture(&mut h, "histogram_fit");
    h.get_by_label("Clear").click();
    h.run_steps(3);
    assert_eq!(marked(&h, &commands), None);
}

#[test]
fn a_bar_lights_its_places_in_the_trace_and_its_events_on_the_timeline() {
    let (mut h, commands, points) = shown(true);
    let bar = middle(&h);
    let bar = pos2(histogram(&h).plot_rect().expect("bars").left() + 6.0, bar.y);
    h.hover_at(bar);
    picture(&mut h, "histogram_beside_trace");
    click(&mut h, bar);
    let lit = shared(&h, &commands).highlight.expect("the bar's events");
    assert_eq!((lit.run, lit.track), (points.run, points.track));
    let values: Vec<f64> = lit.ordinals().iter().map(|nth| volts(usize::try_from(*nth).expect("few"))).collect();
    let (low, high) = values.iter().fold((f64::MAX, f64::MIN), |(low, high), value| (low.min(*value), high.max(*value)));
    assert!(!values.is_empty() && high - low < 0.02, "the events of one bar: {low} to {high}");
    picture(&mut h, "histogram_selected_beside_trace");
}

#[test]
fn what_another_view_marks_lights_its_bars() {
    let (mut h, commands, points) = shown(false);
    let above: Vec<u64> = (0..POINTS as u64).filter(|nth| volts(*nth as usize) > 1.68).collect();
    let marked = Highlight::new((points.run, points.track), above);
    let context = sw_timeline_ui::view_context(&h.ctx, commands.captures().clock().key());
    context.update(|shared| shared.highlight = Some(marked.clone())).expect("the context takes it");
    picture(&mut h, "histogram_lit");
    assert_eq!(shared(&h, &commands).highlight, Some(marked), "the view changes nothing of it");
}

#[test]
fn the_keyboard_zooms_the_values_and_brings_them_all_back() {
    let (mut h, _commands, _) = shown(false);
    let bar = middle(&h);
    click(&mut h, bar);
    let whole = |h: &Harness<'_, State>| histogram(h).shows_every_bin();
    assert!(whole(&h));
    h.key_press(Key::Plus);
    h.run_steps(30);
    assert!(!whole(&h), "closer");
    h.key_press_modifiers(Modifiers::NONE, Key::Home);
    h.run_steps(30);
    assert!(whole(&h), "all of it");
}

/// The timeline has a 3D mouse until the histogram beside it is clicked, and has it back after a click of its own
/// (TL-247).
#[test]
fn a_puck_moves_the_histogram_once_it_is_clicked() {
    let (mut h, _commands, _) = shown(false);
    let push = |h: &mut Harness<'_, State>| {
        give_puck(&h.ctx, Puck { pan_px_per_s: egui::Vec2::ZERO, zoom_per_s: 2.0 });
        h.step();
        h.run_steps(2);
    };
    let window = |h: &Harness<'_, State>| h.state().panel.window().expect("the view is drawn");
    let before = window(&h);
    push(&mut h);
    let nearer = window(&h);
    assert!(nearer.span().get() < before.span().get(), "the timeline has it");
    assert!(histogram(&h).shows_every_bin());

    let bars = middle(&h);
    click(&mut h, bars);
    let kept = window(&h);
    push(&mut h);
    assert!(!histogram(&h).shows_every_bin(), "the histogram has it");
    assert_eq!(window(&h), kept, "and the timeline stays");

    // the timeline is the left half of the window
    click(&mut h, pos2(WIDE[0] * 0.25, WIDE[1] * 0.6));
    let kept = window(&h);
    push(&mut h);
    assert!(window(&h).span().get() < kept.span().get(), "the timeline has it back");
}
