//! A view whose tracks leave the project says so and offers Remove, and shows them again once they are back (TL-368):
//! the XY view, the spectrum, the table and the histogram alike. The window of a view alone is woken for it.

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::views::beside;
use crate::{Page, Side, State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use eventfull_view::Selection;
use futures_lite::future::block_on;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _, Tapes as _};
use sw_api_types::{SeriesChannel, SessionTime, TrackPair, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_capture_api::{Capture as _, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, SampledOwned, TrackKind};
use sw_spectrum_ui::SpectrumWidget;
use sw_timeline_ui::{EventTableWidget, HistogramWidget, XY_VIEW, XyWidget};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Unit as _;
use ww_si::units::{Second, Volt};
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Nanos, Prefix, SIExprOwned};

/// What the views say of tracks that left the project.
const REMOVED: &str = "were removed from the project";
/// Samples of each channel of the pair: a second of them.
const SAMPLES: u32 = 8_000;
/// Items of the track of points.
const ITEMS: usize = 5;

/// `value` of the unit `expr`.
pub(crate) fn quantity(value: f64, expr: SIExprOwned) -> AnyQuantityOwned {
    AnyQuantityOwned {
        prefix: Prefix::Unit,
        value: NumericValue::F64(value),
        unit: expr,
    }
}

pub(crate) fn when(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A track `called` of `kind` in V.
pub(crate) fn track(called: &str, kind: TrackKind, sampled: Option<SampledOwned>) -> NewTrackOwned {
    let text = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    NewTrackOwned { name: text(called), kind, unit: text("V"), sampled }
}

/// The timeline over a run the person made, finished: two channels of samples and a track of points.
struct Made {
    commands: TestSession,
    x: TrackRef,
    y: TrackRef,
    points: TrackRef,
}

impl Made {
    fn new() -> Self {
        let (actors, clock) = person_at_held();
        let commands = TestSession::new(actors, clock);
        let served = commands.clone().served();
        let cx = CallContext::local();
        let tracks = block_on(async {
            let sampled = || {
                let period = quantity(1.0 / f64::from(SAMPLES), SIExprOwned::from(Second::EXPR));
                Some(SampledOwned { start: when(0), period, channels: 1 })
            };
            let tracks = vec![
                track("x", TrackKind::Series, sampled()),
                track("y", TrackKind::Series, sampled()),
                track("points", TrackKind::Points, None),
            ];
            let new = NewTracksOwned { tape: None, tracks: MaxLen::new(tracks).expect("a few") };
            let tracks = served.capture().create_tracks(&cx, new).await.expect("made");
            for (track, shift) in tracks.iter().zip([0.0, 1.0]) {
                let at = |n: u32| (f64::from(n) / 48.0).mul_add(std::f64::consts::TAU, shift).sin();
                let values = MaxLen::new((0..SAMPLES).map(at).collect()).expect("a call's worth");
                served.capture().append_samples(&cx, *track, values, None).await.expect("written");
            }
            let volt = || SIExprOwned::from(Volt::EXPR);
            let item = |n: usize| MadeItemOwned {
                at: when(i64::try_from(n).expect("few") * 100_000_000),
                end: None,
                value: MadeValueOwned::Quantity(quantity(n as f64, volt())),
            };
            let items = MaxLen::new((0..ITEMS).map(item).collect()).expect("a few");
            served.capture().append(&cx, tracks[2], items).await.expect("written");
            let tapes = served.session().tapes().list(&cx).await.expect("listed");
            let run = sw_api_types::TapeRun { tape: tapes[0].tape, run: tracks[0].run };
            served.capture().finish(&cx, run).await.expect("finished");
            tracks
        });
        Self { commands, x: tracks[0], y: tracks[1], points: tracks[2] }
    }

    /// The timeline over it.
    fn window(&self) -> Harness<'static, State> {
        let mut h = harness(self.commands.clone());
        settle(&mut h);
        h
    }

    fn pair(&self) -> TrackPair {
        let channel = |track: TrackRef| SeriesChannel { run: track.run, track: track.track, channel: 0 };
        TrackPair { x: channel(self.x), y: channel(self.y) }
    }

    fn undo(&self) {
        block_on(self.commands.clone().served().session().history().undo(&CallContext::local())).expect("undone");
    }

    fn redo(&self) {
        block_on(self.commands.clone().served().session().history().redo(&CallContext::local())).expect("redone");
    }
}

/// How much `side` shows of its tracks.
fn shown(side: &Side) -> usize {
    match side {
        Side::Xy(xy) => xy.path().map_or(0, |layer| layer.path.len()),
        Side::Spectrum(view) => view.spectrum().map_or(0, |spectrum| spectrum.channels.len()),
        Side::Table(table) => table.table().map_or(0, eventfull_view::table::EventTable::len),
        Side::Histogram(histogram) => histogram.values(),
        Side::Timeline(_) | Side::DemoXy(_) => panic!("no view of a track"),
    }
}

fn shows(h: &Harness<'_, State>) -> usize {
    shown(h.state().side.as_ref().expect("a view beside the timeline"))
}

/// Checks that the view says its tracks were removed and offers Remove, or, when not `gone`, none of it.
fn says_removed(h: &Harness<'_, State>, gone: bool) {
    assert_eq!(h.query_by_label_contains(REMOVED).is_some(), gone, "the view says so");
    assert_eq!(h.query_by_label("Remove").is_some(), gone, "and offers Remove");
}

/// An undo takes the tracks of `side` away and a redo brings them back: the view follows both.
fn follows(made: &Made, side: Side, all: usize) {
    let mut h = made.window();
    let selected = TickSpan::new(Tick(100_000_000), Tick(900_000_000)).expect("in order");
    let context = sw_linked_ui::view_context(&h.ctx, made.commands.captures().clock().key());
    context
        .update(|shared| shared.selection = Selection::range_on(selected, [made.x.track, made.y.track]))
        .expect("selected");
    beside(&mut h, side);
    h.run_steps(4);
    assert_eq!(shows(&h), all, "the view shows its tracks");
    says_removed(&h, false);

    made.undo();
    h.run_steps(4);
    says_removed(&h, true);
    let led = h.state_mut().side.as_mut().expect("a view").widget().frame_spec().led;
    assert!(led.is_some_and(|(_, why)| why.contains(REMOVED)), "the tile's light says it too");

    made.redo();
    h.run_steps(8);
    says_removed(&h, false);
    assert_eq!(shows(&h), all, "the tracks are back");
}

#[test]
fn an_xy_view_says_that_its_tracks_were_removed_and_shows_them_once_back() {
    let made = Made::new();
    let view = XyWidget::on(made.pair());
    follows(&made, Side::Xy(Box::new(view)), usize::try_from(SAMPLES).expect("fits"));
}

#[test]
fn a_spectrum_view_says_that_its_series_was_removed_and_shows_it_once_back() {
    let made = Made::new();
    let view = SpectrumWidget::on(made.x);
    follows(&made, Side::Spectrum(Box::new(view)), 1);
}

#[test]
fn a_spectrum_view_of_the_selection_says_that_its_series_was_removed() {
    follows(&Made::new(), Side::Spectrum(Box::default()), 1);
}

#[test]
fn a_table_says_that_its_track_was_removed_and_shows_it_once_back() {
    let made = Made::new();
    let view = EventTableWidget::on(made.points);
    follows(&made, Side::Table(Box::new(view)), ITEMS);
}

#[test]
fn a_histogram_says_that_its_track_was_removed_and_shows_it_once_back() {
    let made = Made::new();
    let view = HistogramWidget::on(made.points);
    follows(&made, Side::Histogram(Box::new(view)), ITEMS);
}

/// A removed tape takes the tracks for good. The view alone in its window is woken to say so, and Remove asks the app to
/// close it.
#[test]
fn a_view_alone_in_its_window_is_woken_when_its_tape_is_removed() {
    let made = Made::new();
    let mut h = made.window();
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(made.pair()))));
    h.state_mut().page = Page::Side;
    h.run_steps(8);
    let woken = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&woken);
    h.ctx.set_request_repaint_callback(move |_| {
        asked.fetch_add(1, Ordering::SeqCst);
    });
    h.run_steps(8);
    assert_eq!(woken.load(Ordering::SeqCst), 0, "at rest the view asks for no frame");

    let served = made.commands.clone().served();
    let cx = CallContext::local();
    block_on(async {
        let tapes = served.session().tapes().list(&cx).await.expect("listed");
        served.session().tapes().remove(&cx, tapes[0].tape).await.expect("removed");
    });
    h.state_mut().calls.settle();
    assert!(woken.load(Ordering::SeqCst) > 0, "the removal wakes the window");
    h.run_steps(2);
    says_removed(&h, true);
    assert_eq!(shows(&h), 0, "the old path is gone");

    h.get_by_label("Remove").click();
    h.run_steps(2);
    let closing = sw_panels::take_closing(&h.ctx);
    assert_eq!(closing.len(), 1, "the app is asked to close the view");
    assert_eq!(closing[0].widget.kind.as_str(), XY_VIEW);
}
