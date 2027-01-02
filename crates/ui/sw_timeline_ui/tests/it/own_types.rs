//! A track of a type only its file defines (TL-381): a state per enum and bool, the fields of the variant that holds, an
//! option, a result and a short array each have a lane, chosen in the menu or through the command API.

use crate::record::Bench;
use crate::spectrogram::{choose_far, open_menu};
use crate::{HELD_AT_NS, State, harness_stepped, settle};
use egui::accesskit::Toggled;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::{Harness, Node};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, SplitChoiceOwned, Splits as _, TrackSplitInfoOwned};
use sw_api_types::TrackId;
use sw_capture::{EventsTrack, Tick, TrackHints};
use sw_own_types_testkit::{Drive, Mode, PATH, Status, item_crate};
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Against a hang only: a choice is made in a few frames.
const WAIT: Duration = Duration::from_secs(10);
/// A window with room for every lane of the made type.
const TALL: [f32; 2] = [900.0, 1_400.0];
/// The submenu, as the menu names it while it is folded.
const SPLIT: &str = "Split into lanes ⏵";

/// Three items a second apart: each variant of the enum with fields once, the option once, the error last.
fn items() -> [Status; 3] {
    let speed = Drive::Speed { rpm: 900, note: "warm".to_owned() };
    [
        Status { on: true, cells: [1, 2, 3], last: Ok(3), ..Status::default() },
        Status {
            mode: Mode::Run,
            drive: speed,
            limit: Some(20),
            last: Ok(3),
            ..Status::default()
        },
        Status {
            mode: Mode::Run,
            drive: Drive::Hold(40),
            last: Err(()),
            deep: (7, true),
            ..Status::default()
        },
    ]
}

/// A timeline of [items], its track and its session.
fn with_items() -> (Bench, Harness<'static, State>, TrackId) {
    with_items_in(TALL)
}

/// [with_items] in a window of `size`.
pub(crate) fn with_items_in(size: [f32; 2]) -> (Bench, Harness<'static, State>, TrackId) {
    let bench = Bench::new();
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    capture.carry(item_crate()).expect("the file defines the type");
    let shape = EventsTrack {
        label: "status",
        dimensions: &[],
        item_crate: item_crate().version.clone(),
        item_path: PATH,
        item_wire: item_crate().wire,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for (at, item) in [1_000_000_000, 2_000_000_000, 3_000_000_000].map(Tick).into_iter().zip(items()) {
        writer.push(at, at, 0, &item.bytes()).expect("written");
    }
    bench.commands.captures().show(capture.id()).expect("on its track");
    drop(writer);
    capture.close().expect("closed");
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (size, 1.0 / 60.0));
    settle(&mut h);
    (bench, h, track)
}

/// The entry `label` of the open menu: the head of the lane that it turns bears the same name.
fn entry<'h>(h: &'h Harness<'_, State>, label: &'h str) -> Node<'h> {
    h.get_by(move |node| node.label().is_some_and(|own| own == label) && node.toggled().is_some())
}

/// Whether the entry `label` is ticked.
fn ticked(h: &Harness<'_, State>, label: &str) -> Option<Toggled> {
    entry(h, label).accesskit_node().toggled()
}

/// Picks the entry `label` of the open menu.
fn pick(h: &mut Harness<'_, State>, label: &str) {
    entry(h, label).scroll_to_me();
    h.run_steps(30);
    entry(h, label).click();
    h.run_steps(2);
}

/// How the track splits, as an agent reads it.
fn split(bench: &Bench, track: TrackId) -> TrackSplitInfoOwned {
    let served = bench.commands.clone().served();
    bench
        .run(async { served.session().splits().read(&CallContext::local(), track).await })
        .expect("read")
}

/// The paths of the parts whose lanes show.
fn showing(bench: &Bench, track: TrackId) -> Vec<String> {
    split(bench, track)
        .parts
        .iter()
        .filter(|part| part.shows)
        .map(|part| part.path.as_str().to_owned())
        .collect()
}

/// Has the lanes of `track` show as `choice` says, as a script or an agent does.
pub(crate) fn choose_by_command(bench: &Bench, track: TrackId, choice: SplitChoiceOwned) {
    let served = bench.commands.clone().served();
    bench
        .run(async { served.session().splits().choose(&CallContext::local(), track, choice).await })
        .expect("chosen");
}

/// Draws until the lane labelled `lane` shows: what a lane says is computed anew, off the UI's thread, after a choice is kept.
pub(crate) fn until_drawn(h: &mut Harness<'_, State>, lane: &str) {
    let started = Instant::now();
    while h.query_by_label(lane).is_none() {
        assert!(started.elapsed() < WAIT, "{lane} never came: {:?}", h.state().panel.error());
        std::thread::yield_now();
        h.step();
    }
}

/// Steps the window until the lanes of `wanted` show.
#[track_caller]
fn until(h: &mut Harness<'_, State>, (bench, track): (&Bench, TrackId), wanted: impl Fn(&[String]) -> bool) {
    let started = Instant::now();
    while !wanted(&showing(bench, track)) {
        assert!(
            started.elapsed() < WAIT,
            "it never came: {:?}, {:?}",
            showing(bench, track),
            h.state().panel.error()
        );
        bench.run(tokio::task::yield_now());
        h.step();
    }
    settle(h);
}

#[test]
fn each_part_of_a_value_has_a_lane_empty_where_an_item_does_not_have_it() {
    let (_bench, h, track) = with_items();
    assert_eq!(h.state().panel.error(), None);
    assert!(h.state().panel.lane_rect(track).is_some(), "the items keep their lane");
    for told in [
        "on: true, false",
        "mode: Idle, Run",
        "drive: Off, Speed, Hold",
        "drive.Speed.rpm: 900",
        "drive.Speed.note: warm",
        "drive.Hold: 40",
        "last: 3",
        "last.Err: Hot",
        "outer.inner.closed: false, true",
    ] {
        assert!(h.query_by_label(told).is_some(), "no lane tells {told}");
    }
    for graph in ["limit", "cells.0", "cells.1", "cells.2", "level"] {
        assert!(h.query_all_by_label_contains(graph).next().is_some(), "no graph of {graph}");
    }
}

#[test]
fn the_lanes_chosen_by_a_command_show_in_the_open_timeline_and_are_kept() {
    let (bench, mut h, track) = with_items();
    let paths = ["mode", "drive.Hold"].map(|path| MaxLen::new(path.to_owned()).expect("short"));
    choose_by_command(&bench, track, SplitChoiceOwned::Only { paths: MaxLen::new(paths.to_vec()).expect("two") });
    settle(&mut h);
    assert!(h.query_by_label("mode: Idle, Run").is_some());
    assert!(h.query_by_label("drive.Hold: 40").is_some());
    assert!(h.query_by_label("drive: Off, Speed, Hold").is_none(), "hidden");
    assert_eq!(
        showing(&bench, track),
        ["mode", "drive.Hold"],
        "the timeline kept the choice, and changed nothing of it"
    );

    choose_by_command(&bench, track, SplitChoiceOwned::Items);
    settle(&mut h);
    assert!(h.query_by_label("mode: Idle, Run").is_none(), "the items alone");
    assert!(h.state().panel.lane_rect(track).is_some());
    assert_eq!(showing(&bench, track), [""; 0]);
}

#[test]
fn the_menu_of_the_lane_ticks_the_parts_that_show_and_turns_one() {
    let (bench, mut h, track) = with_items();
    open_menu(&mut h, track);
    choose_far(&mut h, SPLIT);
    assert_eq!(ticked(&h, "All"), Some(Toggled::True));
    assert_eq!(ticked(&h, "mode"), Some(Toggled::True));
    pick(&mut h, "mode");
    until(&mut h, (&bench, track), |paths| !paths.iter().any(|path| path == "mode"));
    until_drawn(&mut h, "drive: Off, Speed, Hold"); // the others stay
    assert!(h.query_by_label("mode: Idle, Run").is_none(), "its lane is gone");

    h.key_press(egui::Key::Escape);
    settle(&mut h);
    open_menu(&mut h, track);
    choose_far(&mut h, SPLIT);
    assert_eq!(ticked(&h, "All"), Some(Toggled::False));
    pick(&mut h, "None, the items alone");
    until(&mut h, (&bench, track), <[_]>::is_empty);
    assert!(h.query_by_label("drive: Off, Speed, Hold").is_none());
    assert_eq!(h.state().panel.error(), None);
}
