//! A series lane's menu offers Analyse ▸ XY with ▸ each other channel of its run: it opens the XY view bound to the
//! pair (TL-262). The view draws the first channel across and the second up, and shares the timeline's view context: a
//! click on the path puts the cursor at that sample's time, on the session's clock.

use crate::sound::{opened_at, opened_channels, person_at_held};
use crate::views::{beside, click, opened_from, shared};
use crate::{Side, State, harness_of, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::f64::consts::TAU;
use std::sync::Arc;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{SeriesChannel, TrackPair};
use sw_commands::{Commands, Threads};
use sw_timeline_ui::{TimelinePanel, XY_VIEW, XyWidget};
use ww_si::Nanos;

/// The clip's rate, in frames a second.
const RATE: u32 = 8_000;
/// The clip's frames: one turn of the circle, a quarter of a second.
const FRAMES: u32 = 2_000;
/// Where the clip starts on the session's clock: its own clock counts from its start.
const START_NS: i64 = 1_000_000_000;
/// The sample the test clicks: a quarter turn, at the circle's top.
const CLICKED: u32 = 500;

/// The timeline over a stereo clip at [START_NS] whose left channel is a cosine and right a sine, one turn: the
/// window, the session and the pair of its channels.
fn circle(dir: &std::path::Path) -> (Harness<'static, State>, Commands, TrackPair) {
    let (actors, clock) = person_at_held();
    let commands = Commands::new(actors, clock, Arc::new(Threads), [7; 16]);
    let level = |turns: f64| (f64::from(i16::MAX) * 0.8 * turns).round() as i64;
    let frames: Vec<i64> = (0..FRAMES)
        .flat_map(|n| {
            let angle = TAU * f64::from(n) / f64::from(FRAMES);
            [level(angle.cos()), level(angle.sin())]
        })
        .collect();
    let track = opened_channels(&commands, dir, (RATE, 2), &frames, Nanos::new(START_NS));
    let run = commands
        .captures()
        .store()
        .snapshot()
        .expect("a snapshot")
        .closed
        .first()
        .copied()
        .expect("the clip's run");
    let channel = |channel| SeriesChannel { track, channel };
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    (h, commands, TrackPair { run, x: channel(0), y: channel(1) })
}

fn xy<'h>(h: &'h Harness<'_, State>) -> &'h XyWidget {
    match &h.state().side {
        Some(Side::Xy(xy)) => xy,
        _ => panic!("an XY view beside the timeline"),
    }
}

#[test]
fn analyse_xy_with_draws_a_stereo_clips_channels_as_a_circle_and_a_click_moves_the_cursor() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, pair) = circle(dir.path());
    let right = format!("{} · channel 2", sw_sound::LABEL);
    let menu = ["Analyse ⏵", "XY with ⏵", right.as_str()];
    opened_from(&mut h, &commands, (pair.x.track, &menu), (XY_VIEW, "XY view"), &WidgetSourceOwned::Pair(pair));

    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert_eq!(xy(&h).error(), None);
    let layer = xy(&h).path().expect("the path read");
    assert_eq!(layer.name, format!("{0} · channel 1 against {0} · channel 2", sw_sound::LABEL));
    assert_eq!(layer.path.len(), FRAMES as usize, "a point per frame");
    let top = layer.path.point(CLICKED as usize).expect("the clicked sample");
    assert!(top[0].abs() < 0.01 && top[1] > 0.7, "a quarter turn is the circle's top: {top:?}");
    h.snapshot_options("xy_circle", &sw_ui_testkit::snapshot_options());

    let at = xy(&h).screen_of(CLICKED as usize).expect("drawn");
    click(&mut h, at);
    let at_ns = START_NS + i64::from(CLICKED) * 1_000_000_000 / i64::from(RATE);
    assert_eq!(
        shared(&h, &commands).cursor.map(|tick| tick.0),
        Some(at_ns),
        "the sample's time on the session's clock"
    );
}

#[test]
fn a_mono_clips_menu_offers_no_xy_and_says_why() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(FRAMES as usize).collect();
    let (commands, track) = opened_at(dir.path(), RATE, &samples);
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    crate::spectrogram::open_menu(&mut h, track);
    crate::spectrogram::choose(&mut h, "Analyse ⏵");
    crate::spectrogram::choose(&mut h, "XY with ⏵");
    let none = h.get_by_label("No other channel");
    assert!(none.accesskit_node().is_disabled(), "off: the run holds one channel");
}
