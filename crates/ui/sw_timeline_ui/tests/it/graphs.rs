//! The numbers in a recorded track's items draw as graphs (TL-378): a new project opens them so, one kept with a layout
//! opens as it was laid out, and a graph's own menu goes back to the items.

use crate::record::Bench;
use crate::session::TestSession;
use crate::sound::{person_at_held, press_with};
use crate::spectrogram::choose_far;
use crate::{HELD_AT_NS, State, harness, settle};
use egui::PointerButton;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::LayoutOwned;
use futures_lite::future::block_on;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::TrackId;
use sw_api::sw_session_api::{FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _, ViewLayoutOwned};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

/// A stream of chunks: each a number and a text.
const CHUNKS: &str = "console[0].received";
/// The graph of the chunks' numbers.
const NUMBERS: &str = "console[0].received.number";

/// A recording of three chunks, and their track.
fn recorded() -> (Bench, TrackId) {
    let bench = Bench::new();
    let run = bench.record(&[CHUNKS]);
    for (at_ns, text) in [(1_000_000_000, "boot"), (1_500_000_000, "ready"), (2_500_000_000, "idle")] {
        bench.send(run, at_ns, |pw0| pw0.consoles()[0].receive(text));
    }
    let (tracks, _) = bench.tracks(run);
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    (bench, tracks[0])
}

/// The file of two topics that the tests of the MCAP reader made by hand: `/bench` has the number `v`.
const MCAP: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/by_hand");
/// Against a hang only: a few messages are read well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// The middle of what says it is of the graph, its head; `None` while no graph is drawn.
fn graph(h: &Harness<'_, State>) -> Option<egui::Pos2> {
    let bounds = h.query_all_by_label_contains(NUMBERS).find_map(|node| node.accesskit_node().bounding_box())?;
    #[expect(clippy::cast_possible_truncation, reason = "points on screen")]
    let at = |from: f64, to: f64| f64::midpoint(from, to) as f32;
    Some(egui::pos2(at(bounds.x0, bounds.x1), at(bounds.y0, bounds.y1)))
}

#[test]
fn a_new_project_draws_the_numbers_of_a_struct_beside_its_items() {
    let (bench, track) = recorded();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    assert!(h.state().panel.lane_rect(track).is_some(), "the texts keep a lane");
    assert!(graph(&h).is_some(), "the numbers have a graph");
}

#[test]
fn a_project_with_a_layout_opens_as_it_was_laid_out() {
    let (bench, track) = recorded();
    let bytes = LayoutOwned::new("session").to_ww_bytes_owned().expect("encodes");
    let layout = ViewLayoutOwned { bytes: MaxLen::new(bytes).expect("a small layout") };
    let served = bench.commands.clone().served();
    bench.run(served.session().set_layout(&CallContext::local(), layout)).expect("kept");
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    assert!(h.state().panel.lane_rect(track).is_some());
    assert_eq!(graph(&h), None, "one lane, as before");
}

/// The numbers of a file are curves in a project that holds a layout from before there were graphs, or one an agent made.
#[test]
fn the_numbers_of_an_mcap_file_are_curves_in_a_project_with_a_layout() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let file = dir.path().join("bench.mcap");
    std::fs::write(&file, MCAP).expect("written");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let (served, cx) = (commands.clone().served(), CallContext::local());
    let session = served.session();
    let bytes = LayoutOwned::new("session").to_ww_bytes_owned().expect("encodes");
    let layout = ViewLayoutOwned { bytes: MaxLen::new(bytes).expect("a small layout") };
    block_on(session.set_layout(&cx, layout)).expect("kept");
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    block_on(session.tapes().open_file(&cx, path, None, Spill::Ask)).expect("opened");

    let mut h = harness(commands.clone());
    let since = Instant::now();
    while block_on(session.jobs().list(&cx))
        .expect("the jobs")
        .iter()
        .any(|job| job.state == JobStateOwned::Running)
    {
        assert!(since.elapsed() < WAIT, "the file is still read");
        h.step();
    }
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    assert!(
        h.query_all_by_label_contains("bench.v.value").next().is_some(),
        "the number is a graph, not a row of bars"
    );
}

#[test]
fn the_menu_of_a_graph_goes_back_to_the_items() {
    let (bench, track) = recorded();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let head = graph(&h).expect("the numbers have a graph");
    h.hover_at(head);
    press_with(&mut h, head, true, PointerButton::Secondary);
    press_with(&mut h, head, false, PointerButton::Secondary);
    h.run_steps(2);
    choose_far(&mut h, "Items");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert_eq!(graph(&h), None, "the items alone");
    assert!(h.state().panel.lane_rect(track).is_some());
    assert!(bench.commands.view_layout().is_some(), "the project keeps the choice");
}
