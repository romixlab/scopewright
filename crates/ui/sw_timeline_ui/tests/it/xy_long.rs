//! An XY view of a long run (TL-367): it reads a step a frame and says how far it is, draws no more samples than the
//! setting `timeline.xy_samples_max` lets it and says so, and draws the rest once that is raised in any window.

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::xy::growing;
use crate::{Side, State, harness_of, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sw_across::Across;
use sw_settings::{TimelineSettings, XySamplesMax};
use sw_timeline_ui::{TimelinePanel, XyWidget, give_xy_samples_max};
use ve_widget::Widget as _;

/// The samples of a turn of the circle the runs draw: a picture of a film.
const TURN: usize = 480;
/// More frames than any read here takes.
const FRAMES_MAX: usize = 100;

/// The settings with `samples` as the most an XY view draws.
fn at_most(samples: u32) -> TimelineSettings {
    TimelineSettings {
        xy_samples_max: XySamplesMax::try_from(samples).expect("in range"),
        ..TimelineSettings::default()
    }
}

/// The timeline, and an XY view beside it over a closed run of `samples` that draws a circle again and again.
fn film(samples: usize, settings: TimelineSettings) -> Harness<'static, State> {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let mut run = growing(commands.captures().begin(1).expect("a run"));
    let part =
        |f: fn(f32) -> f32| -> Vec<f32> { (0..samples).map(|n| f(std::f32::consts::TAU * (n % TURN) as f32 / TURN as f32)).collect() };
    run.x.push_samples(&part(f32::cos)).expect("written");
    run.y.push_samples(&part(f32::sin)).expect("written");
    let pair = run.pair;
    drop((run.x, run.y));
    run.capture.close().expect("closed");
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    give_xy_samples_max(&h.ctx, settings);
    let mut xy = XyWidget::on(pair);
    xy.init(&h.state().cx);
    h.state_mut().side = Some(Side::Xy(Box::new(xy)));
    h
}

fn view<'h>(h: &'h Harness<'_, State>) -> &'h XyWidget {
    match &h.state().side {
        Some(Side::Xy(xy)) => xy,
        _ => panic!("an XY view beside the timeline"),
    }
}

/// The samples of the path the view has.
fn has(h: &Harness<'_, State>) -> usize {
    view(h).path().map_or(0, |layer| layer.path.len())
}

#[test]
fn a_long_run_is_read_over_frames_and_the_view_says_how_far() {
    let samples = 1000 * TURN;
    let mut h = film(samples, TimelineSettings::default());
    let (mut last, mut said) = (0, 0);
    for _ in 0..FRAMES_MAX {
        h.step();
        let now = has(&h);
        assert!(now - last <= 1 << 15, "a frame reads a step: {last} to {now}");
        last = now;
        said += usize::from(h.query_by_label_contains("Reading the path").is_some());
        if now == samples {
            break;
        }
    }
    assert_eq!((last, view(&h).error(), view(&h).limit()), (samples, None, None), "every sample");
    assert!(said >= 5, "{said} frames said so");
    h.run_steps(2);
    assert!(h.query_by_label_contains("Reading the path").is_none(), "whole");
}

#[test]
fn a_run_over_the_limit_shows_its_first_samples_says_so_and_goes_on_once_it_is_raised() {
    let mut h = film(5_000, at_most(2_000));
    h.run_steps(4);
    assert_eq!((has(&h), view(&h).error()), (2_000, None));
    let said = view(&h).limit().expect("the limit is reached");
    assert!(said.starts_with("This view draws the first 2000 of 5000 samples"), "{said}");
    assert!(said.contains("timeline.xy_samples_max"), "it names the setting: {said}");
    assert!(h.query_by_label_contains("the first 2000 of 5000 samples").is_some(), "on the view");

    // raised in another window
    let other = egui::Context::default();
    let _joined = Across::of(&h.ctx).join(&other);
    give_xy_samples_max(&other, at_most(4_000));
    h.run_steps(3);
    assert_eq!(has(&h), 4_000);
    give_xy_samples_max(&other, TimelineSettings::default());
    h.run_steps(3);
    assert_eq!((has(&h), view(&h).limit()), (5_000, None));
    assert!(h.query_by_label_contains("of 5000 samples").is_none());
}
