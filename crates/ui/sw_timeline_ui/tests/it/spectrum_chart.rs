//! What the Spectrum view reads on its chart (TL-291): the harmonics of a tone and how clean it is, two cursors, a limit
//! that is passed, a trace kept to compare with, the newest samples live with their average and highest, and one
//! frequency marked on the spectrogram and the spectrum alike. A picture of each.

use crate::session::TestSession;
use crate::sound::{RATE, SECONDS, opened_channels, opened_with, person_at_held};
use crate::spectrogram::{choose, computed};
use crate::spectrum::select;
use crate::views::beside;
use crate::xy::growing;
use crate::{Page, Side, State, harness_stepped, settle};
use egui::{Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_api_types::{TrackId, TrackRef};
use sw_spectrum_ui::SpectrumWidget;
use sw_timeline_ui::TimelinePanel;
use ww_si::Nanos;

/// The window: its right half, where the view is, has room for the list beside the chart.
const WIDE: [f32; 2] = [1500.0, 620.0];
/// The fundamental, a whole bin of 4096 points at [RATE].
const TONE_HZ: f64 = 500.0;

/// A clip of a tone with a second harmonic at 1 % of it, a third at 0.1 %, a hum at 62.5 Hz and a little noise that is the
/// same in every run.
fn distorted(gain: f64) -> Vec<i64> {
    let mut noise = 1u32;
    (0..i64::from(RATE * SECONDS))
        .map(|k| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = f64::from(noise) / f64::from(u32::MAX) - 0.5;
            let sine = |times: f64| (std::f64::consts::TAU * TONE_HZ * times * k as f64 / f64::from(RATE)).sin();
            let wave = 0.5 * sine(1.0) + 0.005 * sine(2.0) + 0.0005 * sine(3.0) + 0.002 * sine(0.125) + 0.0004 * hiss;
            (wave * gain * f64::from(i16::MAX)).round() as i64
        })
        .collect()
}

/// The view over a span of `samples`, with `look` as a layout saves it, and the track.
fn shown(dir: &std::path::Path, look: serde_json::Value) -> (Harness<'static, State>, TestSession, TrackId) {
    let (commands, track) = opened_with(dir, &distorted(1.0));
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (WIDE, 1.0 / 60.0));
    settle(&mut h);
    select(&mut h, track);
    beside(&mut h, Side::Spectrum(Box::new(saved(&look))));
    h.run_steps(3);
    (h, commands, track)
}

/// A view with `look`, as a layout keeps it.
fn saved(look: &serde_json::Value) -> SpectrumWidget {
    serde_json::from_value(serde_json::json!({ "look": look })).expect("a saved view")
}

fn view<'h>(h: &'h Harness<'_, State>) -> &'h SpectrumWidget {
    match &h.state().side {
        Some(Side::Spectrum(view)) => view,
        _ => panic!("a Spectrum view beside the timeline"),
    }
}

/// The lines the view reads, joined.
fn readings(h: &Harness<'_, State>) -> String {
    view(h).readings().join("\n")
}

/// Steps until no computation runs and what came is drawn.
fn rest(h: &mut Harness<'_, State>) {
    for _ in 0..100 {
        h.run_steps(3);
        if !view(h).computing() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the spectrum was not computed");
}

/// Clicks the chart at `at` with `held`.
fn click(h: &mut Harness<'_, State>, at: Pos2, held: Modifiers) {
    h.hover_at(at);
    h.event(egui::Event::ModifiersChanged(held));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: held,
        });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(30);
}

/// Saves the picture `name` of the window.
fn picture(h: &mut Harness<'_, State>, name: &str) {
    assert_eq!(view(h).error(), None);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

#[test]
fn harmonics_are_named_and_the_figures_say_how_clean_the_tone_is() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, _track) = shown(dir.path(), serde_json::json!({ "log_frequency": true }));
    let read = readings(&h);
    for tone in [
        "H1 500 Hz \u{2212}9.0 dBFS",
        "H2 1 kHz \u{2212}49.0 dBFS",
        "H3 1.5 kHz",
        "Tone 62.5 Hz",
    ] {
        assert!(read.replace("-", "\u{2212}").contains(tone), "{tone} in {read}");
    }
    // 1 % and 0.1 % together
    assert!(read.contains("THD 1.00"), "{read}");
    // the list gives each tone the prefix the chart gives it
    for tone in ["Tone  62.5 Hz", "H1  500 Hz", "H3  1.5 kHz"] {
        assert!(h.query_by_label_contains(tone).is_some(), "{tone} in the list");
    }
    picture(&mut h, "spectrum_harmonics");

    // the second harmonic as the fundamental: H1 is there now
    h.get_by_label_contains("H2  ").click_secondary();
    h.run_steps(3);
    choose(&mut h, "Count harmonics from it");
    rest(&mut h);
    let read = readings(&h);
    assert!(read.contains("H1 1 kHz"), "{read}");
    choose(&mut h, "Count from the strongest tone");
    rest(&mut h);
    assert!(readings(&h).contains("H1 500 Hz"));
}

#[test]
fn two_cursors_read_their_levels_and_what_lies_between() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, _track) = shown(dir.path(), serde_json::json!({}));
    assert!(!readings(&h).contains("B \u{2212} A"), "no cursor yet");
    // the rows of the tones set them
    h.get_by_label_contains("H1  ").click();
    h.run_steps(3);
    let read = readings(&h);
    assert!(read.contains("A ") && !read.contains("B \u{2212} A"), "{read}");
    click(&mut h, pos2(WIDE[0] * 0.62, WIDE[1] * 0.5), Modifiers::SHIFT);
    let read = readings(&h);
    assert!(read.contains("B \u{2212} A"), "{read}");
    picture(&mut h, "spectrum_cursors");
    choose(&mut h, "× B");
    assert!(!readings(&h).contains("B \u{2212} A"), "taken away");
}

#[test]
fn a_limit_that_is_passed_says_where_and_by_how_much() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let limits = serde_json::json!([
        { "between": [600.0, 4_000.0], "level": -60.0 },
        { "between": [0.0, 400.0], "level": -40.0 },
    ]);
    let look = serde_json::json!({ "limits": limits, "highest": true, "reference": "Sine" });
    let (mut h, _commands, _track) = shown(dir.path(), look);
    let over = h.get_all_by_label_contains("Over the limit by ").count();
    assert!(over >= 1, "the one passed");
    assert!(h.query_all_by_label_contains(" dB at 1 kHz").next().is_some(), "at the second harmonic");
    picture(&mut h, "spectrum_limits");
}

#[test]
fn a_kept_trace_is_compared_with_and_let_go() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, _track) = shown(dir.path(), serde_json::json!({}));
    choose(&mut h, "Compare");
    choose(&mut h, "Hann");
    choose(&mut h, "Rectangular");
    rest(&mut h);
    picture(&mut h, "spectrum_compared");
    choose(&mut h, "Compare");
    rest(&mut h);
}

#[test]
fn two_channels_have_a_name_each_and_a_choice_of_whose_tones_are_listed() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let frames: Vec<i64> = distorted(1.0).into_iter().zip(distorted(0.1)).flat_map(|(left, right)| [left, right]).collect();
    let track = opened_channels(&commands, dir.path(), (RATE, 2), &frames, Nanos::new(0));
    let mut h = harness_stepped(commands, TimelinePanel::default(), (crate::SIZE, 1.0 / 60.0));
    settle(&mut h);
    select(&mut h, track);
    beside(&mut h, Side::Spectrum(Box::default()));
    h.run_steps(3);
    let left = readings(&h);
    assert!(left.contains("H1 500 Hz -9.0 dBFS"), "{left}");
    choose(&mut h, "Right");
    rest(&mut h);
    let right = readings(&h);
    assert!(right.contains("H1 500 Hz -29.0 dBFS"), "{right}");
    picture(&mut h, "spectrum_narrow");
}

#[test]
fn live_shows_the_newest_samples_as_they_come_and_rests_between() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let run = growing(commands.captures().begin(1).expect("a run"));
    let (_capture, mut x, input) = (run.capture, run.x, TrackRef { run: run.pair.x.run, track: run.pair.x.track });
    let mut write = |from: u32, gain: f32, seals: bool| {
        let at = |k: u32| gain * (std::f32::consts::TAU * (k % 16) as f32 / 16.0).sin();
        x.push_samples(&(from..from + 8_192).map(at).collect::<Vec<_>>()).expect("written");
        if seals {
            x.seal().expect("sealed");
        }
    };
    write(0, 0.5, true);
    let found = |commands: &TestSession| sw_jobs::series::series_of(commands.captures().store(), input.track);
    assert_eq!(found(&commands), Some(input), "a series is found while it is written, with every sample sealed");
    let mut h = harness_stepped(commands, TimelinePanel::default(), (WIDE, 1.0 / 60.0));
    settle(&mut h);
    let look = serde_json::json!({ "live": true, "average": true, "highest": true });
    let bound = serde_json::to_value(SpectrumWidget::on(input)).expect("saved");
    let mut both = bound;
    both["look"] = look;
    beside(&mut h, Side::Spectrum(Box::new(serde_json::from_value(both).expect("a saved view"))));
    h.state_mut().page = Page::Side;
    rest(&mut h);
    assert_eq!(view(&h).error(), None);
    let first = view(&h).spectrum().expect("the newest samples").span;
    assert!(view(&h).heading().expect("a heading").contains("Newest"));
    // a second of the same tone ten times weaker: the average lies between, the highest stays
    write(8_192, 0.05, false);
    h.step();
    rest(&mut h);
    let second = view(&h).spectrum().expect("the newest samples");
    assert!(second.span.start() > first.start(), "it moved on");
    let level = sw_sound::level(second.channels[0].iter().sum());
    assert!((level + 29.0).abs() < 0.2, "the newest alone: {level} dBFS");
    let read = readings(&h);
    assert!(read.contains("H1 500 Hz -12.0 dBFS"), "the tones are the average's: {read}");
    picture(&mut h, "spectrum_live");

    choose(&mut h, "Restart");
    rest(&mut h);
    let read = readings(&h);
    assert!(read.contains("H1 500 Hz -29.0 dBFS"), "anew from the newest: {read}");
    choose(&mut h, "Hold");
    write(16_384, 0.5, false);
    rest(&mut h);
    assert!(view(&h).heading().expect("a heading").contains("Held"));
    assert!(readings(&h).contains("-29.0 dBFS"), "on hold nothing new comes in");
}

#[test]
fn the_frequency_under_the_pointer_is_marked_on_the_spectrogram_and_on_the_spectrum() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track) = shown(dir.path(), serde_json::json!({}));
    let lane = h.state().panel.lane_rect(track).expect("the sound's lane");
    crate::span::right_click(&mut h, pos2(lane.left() + 20.0, lane.center().y));
    choose(&mut h, "Spectrogram");
    let output = computed(&mut h, &commands).output.track;
    rest(&mut h);
    // over the spectrum
    h.hover_at(pos2(WIDE[0] * 0.65, WIDE[1] * 0.4));
    h.run_steps(30);
    picture(&mut h, "spectrum_marks_spectrogram");
    // over the spectrogram
    let lane = h.state().panel.lane_rect(output).expect("the spectrogram's lane");
    h.hover_at(pos2(lane.center().x, lane.top() + lane.height() * 0.25));
    h.run_steps(30);
    picture(&mut h, "spectrogram_marks_spectrum");
}
