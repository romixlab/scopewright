//! A tile alone in its window is drawn when its data grows, and only then: no other tile or input gives it a frame
//! (PLAT-8).

use crate::record::Bench;
use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::views::{beside, receive, stop, uart_recording};
use crate::xy::growing;
use crate::{Page, Side, State, harness, settle};
use egui_kittest::Harness;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_api_types::TrackRef;
use sw_timeline_ui::{EventTableWidget, HistogramWidget, XyWidget};

/// The frames in which a tile comes to rest.
const REST_STEPS: usize = 8;

/// How often the window was asked for a frame, now or later.
struct Wakes(Arc<AtomicUsize>);

impl Wakes {
    /// Counts from now on, with the side widget of `h` alone in the window and at rest.
    fn of(h: &mut Harness<'_, State>) -> Self {
        h.state_mut().page = Page::Side;
        h.run_steps(REST_STEPS);
        let count = Arc::new(AtomicUsize::new(0));
        let asked = Arc::clone(&count);
        h.ctx.set_request_repaint_callback(move |_| {
            asked.fetch_add(1, Ordering::SeqCst);
        });
        Self(count)
    }

    /// How many came since the last call.
    fn take(&self) -> usize {
        self.0.swap(0, Ordering::SeqCst)
    }

    /// Checks that nothing asks for a frame, whatever is drawn.
    fn none(&self, h: &mut Harness<'_, State>, when: &str) {
        h.run_steps(REST_STEPS);
        self.take();
        h.run_steps(REST_STEPS);
        assert_eq!(self.take(), 0, "{when}, the tile asks for no frame");
    }
}

#[test]
fn an_xy_view_alone_is_drawn_as_its_run_grows_and_rests_when_it_ends() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let run = growing(commands.captures().begin(1).expect("a run"));
    let (capture, mut x, mut y) = (run.capture, run.x, run.y);
    let mut write = |value: f32| {
        x.push_samples(&[value; 100]).expect("written");
        y.push_samples(&[value; 100]).expect("written");
    };
    write(0.0);
    let mut h = harness(commands.clone());
    settle(&mut h);
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(run.pair))));
    let points = |h: &Harness<'_, State>| match &h.state().side {
        Some(Side::Xy(xy)) => xy.path().expect("the path read").path.len(),
        _ => panic!("an XY view beside the timeline"),
    };
    let wakes = Wakes::of(&mut h);
    wakes.none(&mut h, "while nothing is written");
    for value in [0.5, 1.0] {
        let before = points(&h);
        write(value);
        assert!(wakes.take() > 0, "samples wake the window");
        h.step();
        assert_eq!(points(&h), before + 100, "and the frame draws them");
        wakes.none(&mut h, "until more is written");
    }

    drop((x, y));
    capture.close().expect("closed");
    assert!(wakes.take() > 0, "the end of the run is drawn");
    wakes.none(&mut h, "once the run ended");
    let mut other = growing(commands.captures().begin(2).expect("another run"));
    other.x.push_samples(&[0.0_f32; 100]).expect("written");
    assert_eq!(wakes.take(), 0, "another run's data is not its own");
}

/// Checks that `side`, which shows as many events as `shown` counts, follows the recording of `bench` on `rx` alone in
/// its window.
fn follows_events((bench, rx): (Bench, TrackRef), side: Side, shown: fn(&Side) -> usize) {
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    beside(&mut h, side);
    let events = |h: &Harness<'_, State>| shown(h.state().side.as_ref().expect("the widget"));
    let wakes = Wakes::of(&mut h);
    wakes.none(&mut h, "while nothing comes");
    receive(&bench, rx.run, (3, 4_000_000));
    assert!(wakes.take() > 0, "an event wakes the window");
    wakes.none(&mut h, "until more comes");
    // it reads what is sealed, as the end of the recording does with every event
    stop(&bench);
    assert!(wakes.take() > 0, "the events sealed wake the window");
    h.run_steps(REST_STEPS);
    assert_eq!(events(&h), 4, "and are shown");
    wakes.none(&mut h, "once the recording stopped, its run still open");
}

#[test]
fn a_table_alone_is_drawn_as_its_track_grows_and_rests_when_the_recording_stopped() {
    let (bench, rx) = uart_recording();
    let side = Side::Table(Box::new(EventTableWidget::on(rx)));
    follows_events((bench, rx), side, |side| match side {
        Side::Table(table) => table.table().expect("a table").len(),
        _ => panic!("a table"),
    });
}

#[test]
fn a_histogram_alone_is_drawn_as_its_track_grows_and_rests_when_the_recording_stopped() {
    let (bench, rx) = uart_recording();
    let side = Side::Histogram(Box::new(HistogramWidget::on(rx)));
    follows_events((bench, rx), side, |side| match side {
        Side::Histogram(histogram) => histogram.values(),
        _ => panic!("a histogram"),
    });
}
