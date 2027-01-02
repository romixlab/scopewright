//! What the line under a lane's name says (TL-320): a unit or a rate, never the name of a type in code; what tells lanes of
//! one name apart; the same words in the first frame of a timeline that goes on for another.

use crate::own_types::{choose_by_command, until_drawn};
use crate::record::Bench;
use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::{HELD_AT_NS, State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::sync::atomic::Ordering;
use sw_api::sw_session_api::SplitChoiceOwned;
use sw_capture::{EventsTrack, SeriesTrack, Tick, TrackHints};
use sw_own_types_testkit::{PATH, Status, item_crate};
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use ww_si::{Fixed, Magnitude, Second};
use ww_tape::Element;

/// Against a hang only: a lane is drawn in a few frames.
const FRAMES_MAX: usize = 32;
/// When the items here are, on the session's clock.
const AT_NS: i64 = 1_000_000_000;

fn says(h: &Harness<'_, State>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn a_lane_of_plain_numbers_says_its_rate_and_no_type() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let mut capture = commands.captures().begin(1).expect("a run");
    let shape = SeriesTrack {
        label: "adc",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(8_000).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (_, mut series) = capture.add_series(&shape, Tick(AT_NS), TrackHints::default()).expect("a track");
    series.push_samples(&[0_i16; 8_000]).expect("written");
    drop(series);
    commands.captures().show(capture.id()).expect("on its track");
    capture.close().expect("closed");

    let mut h = harness(commands);
    settle(&mut h);
    assert!(says(&h, "8 kS/s"), "the line says the rate");
    assert!(!says(&h, "i16"), "how a sample is stored is not on the head");
}

#[test]
fn a_lane_of_a_measured_value_says_its_unit() {
    let bench = Bench::new();
    let run = bench.record(&["plug.current"]);
    for (at_ns, current) in [(AT_NS, 250), (2 * AT_NS, 300)] {
        bench.send(run, at_ns, |pw0| pw0.plug().measure(Fixed::new(current)));
    }
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    h.run_steps(2);
    let unit = ["A", "mA"].into_iter().find(|unit| h.query_all_by_label(unit).next().is_some());
    assert!(unit.is_some(), "the line under the name is the unit");
}

#[test]
fn lanes_of_one_name_begin_with_the_device_that_tells_them_apart() {
    let bench = Bench::new();
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    capture.carry(item_crate()).expect("the file defines the type");
    let mut tracks = Vec::new();
    for device in ["left", "right"] {
        let shape = EventsTrack {
            label: "status",
            dimensions: &[("device", device)],
            item_crate: item_crate().version.clone(),
            item_path: PATH,
            item_wire: item_crate().wire,
            spans: false,
        };
        let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        writer.push(Tick(AT_NS), Tick(AT_NS), 0, &Status::default().bytes()).expect("written");
        tracks.push(track);
    }
    bench.commands.captures().show(capture.id()).expect("on their tracks");
    capture.close().expect("closed");
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);

    let mut h = harness(bench.commands.clone());
    h.set_size(egui::vec2(900.0, 1_400.0));
    settle(&mut h);
    // the lanes of every part of both would be too many to grow, and a head of the least height has its name's line alone
    for track in tracks {
        choose_by_command(&bench, track, SplitChoiceOwned::Items);
    }
    for device in ["left", "right"] {
        until_drawn(&mut h, &format!("{device} \u{b7} events"));
    }
}

/// A layout that is loaded, as an edit of its text does at each step of a zoom, makes its timeline anew.
#[test]
fn a_timeline_that_goes_on_for_another_says_the_same_in_its_first_frame() {
    let bench = Bench::new();
    let run = bench.record(&["uart[0].rx"]);
    bench.send(run, AT_NS, |pw0| pw0.uarts()[0].receive(Second::micro(1_000_000_u32), b"ready"));
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    h.get_by_label("UART bytes");
    let lane = bench.tracks(run).0[0];

    // one pass a frame, so that no second one hides what the first drew
    h.ctx.options_mut(|options| options.max_passes = NonZeroUsize::MIN);
    let loading = sw_timeline_ui::keep_play(&h.ctx);
    let mut next = TimelinePanel::default();
    next.init(&h.state().cx);
    drop(core::mem::replace(&mut h.state_mut().panel, next));
    drop(loading);
    for _ in 0..FRAMES_MAX {
        h.step();
        if h.state().panel.lane_rect(lane).is_some() {
            h.get_by_label("UART bytes");
            return;
        }
    }
    panic!("the lane was not drawn: {:?}", h.state().panel.error());
}
