//! The lanes of a quantity's channels in the set-up of its input (REC-25, TL-379): the averages with their unit, a gap
//! while the input is away, and none for a sound.

use crate::{TALL, power};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::SourceRefOwned;
use sw_live::LiveItem;
use sw_panels::{Home, LaneHost, LaneLooks};
use sw_record_testkit::{AT_48K, Bench, POWER, SOUND, source};
use sw_record_ui::{RECORD, RecordPanel};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Fixed;

/// Most frames a test feeds an input for: its readings come beside the frames.
const FED_FRAMES_MAX: usize = 1_000;

/// How long a fed frame lets the session's own threads work.
const FRAME: Duration = Duration::from_millis(5);

/// A width at which the panel is wide with room to spare, in points: the window has a margin.
const WIDE: f32 = 1000.0;

/// The panel once its window told its GPU, in the first frame.
type Shown = Option<RecordPanel>;

/// The panel on `bench` at `width`, its lanes drawn on the window's GPU, its first read answered.
fn panel(bench: &Bench, width: f32) -> Harness<'static, Shown> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let (mut calls, tasks) = (sw_ui_testkit::Calls::new(manual), Arc::clone(&bench.tasks));
    let (api, commands) = (bench.api.clone().promises(runtime.clone()), bench.commands.clone());
    let mut window = Some((api, runtime, render_state));
    let frame = move |ui: &mut egui::Ui, panel: &mut Shown| {
        if let Some((api, runtime, render_state)) = window.take() {
            let cx = sw_panels::context(commands.clone(), runtime, (ui.ctx().clone(), Some(render_state)));
            let host = LaneHost::new(commands.clone(), Home::of(&cx), LaneLooks::default());
            *panel = Some(RecordPanel::new(api, Vec::new()).with_lanes(host));
        }
        calls.frame(ui.ctx());
        panel.as_mut().expect("made in the first frame").ui(ui);
        calls.settle_with(&tasks);
    };
    let mut h = builder
        .with_context_setup(ve_theme::setup)
        .with_size(egui::vec2(width, TALL.y))
        .build_ui_state(frame, None);
    fed(&mut h, "the inputs are read", || {}, |h| h.query_by_label(RECORD).is_some());
    h.run_steps(2);
    h
}

/// Feeds the bench before each frame until `done` holds.
fn fed(h: &mut Harness<'_, Shown>, what: &str, feed: impl Fn(), done: impl Fn(&Harness<'_, Shown>) -> bool) {
    for _ in 0..FED_FRAMES_MAX {
        if done(h) {
            return;
        }
        feed();
        std::thread::sleep(FRAME);
        h.step();
    }
    panic!("{what}: not within {FED_FRAMES_MAX} frames; the panel shows {:#?}", h.root());
}

/// The name of `input` in the list.
fn name(bench: &Bench, input: &SourceRefOwned) -> String {
    let listed = bench.sources().into_iter().find(|listed| listed.source == *input).expect("listed");
    listed.name.as_str().to_owned()
}

/// Opens or closes the set-up of the input `name`.
fn click_set_up(h: &mut Harness<'_, Shown>, name: &str) {
    h.get_by_label(&format!("Set up {name}")).click_accesskit();
    h.run_steps(2);
}

/// What the lane `label` says of itself; `None` while it is not drawn.
fn said(h: &Harness<'_, Shown>, label: &str) -> Option<String> {
    h.query_by_label(label)?.accesskit_node().value()
}

/// How many gaps the current's live track has; `None` before its first value.
fn gaps(bench: &Bench) -> Option<usize> {
    let live = bench.commands.live().expect("live values are kept");
    let track = live.track(&LiveItem { role: POWER.to_owned(), name: "plug.current#0".to_owned() })?;
    let run = track.run.expect("a live track names its run");
    Some(live.captures().store().gaps(run, track.track).len())
}

#[test]
fn a_current_has_a_lane_of_its_averages_in_amperes_under_its_set_up() {
    let bench = Bench::new();
    let mut h = panel(&bench, TALL.x);
    let input = name(&bench, &power());
    let lane = format!("Average of {input}");
    let measure = || bench.power.plug().measure(Fixed::new(120));
    fed(&mut h, "the current is kept", measure, |_| gaps(&bench).is_some());
    assert_eq!(said(&h, &lane), None, "folded away with the set-up");

    click_set_up(&mut h, &input);
    let has_unit = |h: &Harness<'_, Shown>| said(h, &lane).is_some_and(|said| said.starts_with("120") && said.ends_with("120 mA"));
    fed(&mut h, "the lane tells the current with its unit", measure, has_unit);

    click_set_up(&mut h, &input);
    assert_eq!(said(&h, &lane), None, "folded away again");
}

#[test]
fn the_wide_panel_shows_the_lane_beside_the_list_alone() {
    let bench = Bench::new();
    let mut h = panel(&bench, WIDE);
    let input = name(&bench, &power());
    h.get_by_label(&format!("Show {input} beside the list")).click_accesskit();
    let lane = format!("Average of {input}");
    fed(&mut h, "the input is shown large", || {}, |h| h.query_all_by_label(&lane).next().is_some());
    assert_eq!(h.query_all_by_label(&lane).count(), 1, "its row has none");
}

#[test]
fn an_input_that_was_away_has_a_gap() {
    let bench = Bench::new();
    let mut h = panel(&bench, TALL.x);
    let measure = || bench.power.plug().measure(Fixed::new(120));
    fed(&mut h, "the current is kept", measure, |_| gaps(&bench) == Some(0));

    let input = name(&bench, &power());
    let button = format!("Set up {input}");
    bench.commands.unmount(POWER);
    fed(&mut h, "the device is away", || {}, |h| h.query_by_label(&button).is_none());
    bench.commands.mount(POWER, bench.power.clone()).expect("the role is known");
    fed(&mut h, "it is back, after a gap", measure, |_| gaps(&bench) == Some(1));
}

#[test]
fn a_sound_has_its_level_and_no_lane() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = panel(&bench, TALL.x);
    let input = name(&bench, &source(SOUND, "samples"));
    fed(
        &mut h,
        "the button that shows the level",
        || {},
        |h| h.query_by_label(&crate::preview_of(&bench)).is_some(),
    );
    h.get_by_label(&crate::preview_of(&bench)).click_accesskit();
    click_set_up(&mut h, &input);
    fed(
        &mut h,
        "the level in decibels",
        || bench.release(2),
        |h| h.query_all_by_label_contains(" dB").next().is_some(),
    );
    assert!(h.query_all_by_label_contains("Average").next().is_none(), "a lane is for a quantity");
}
