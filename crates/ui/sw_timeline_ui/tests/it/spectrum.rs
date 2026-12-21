//! The Spectrum view (TL-291): Analyse span ▸ Spectrum on a selection over a sound opens the view bound to it, which
//! shows the level against frequency over the span; a view opened first, unbound, computes once a span is selected.

use crate::comments::drag;
use crate::sound::{RATE, SECONDS, opened_with};
use crate::span::right_click;
use crate::spectrogram::choose;
use crate::views::{beside, shared, widget_opened};
use crate::{Side, State, harness_of, settle};
use egui::pos2;
use egui_kittest::Harness;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{TrackId, TrackRef};
use sw_commands::Commands;
use sw_timeline_ui::{SPECTRUM_VIEW, SpectrumWidget, TimelinePanel};

/// The tone of the clip, in hertz: a whole bin of a 4096-point FFT at [RATE].
const TONE_HZ: f64 = 1_000.0;

/// A clip of [SECONDS] at [RATE] of a sine at [TONE_HZ], at half of full scale.
fn tone() -> Vec<i64> {
    let samples = i64::from(RATE * SECONDS);
    let at = |k: i64| (std::f64::consts::TAU * TONE_HZ * k as f64 / f64::from(RATE)).sin();
    (0..samples).map(|k| (at(k) * f64::from(i16::MAX) * 0.5).round() as i64).collect()
}

/// The run of the session's one clip, with its track.
fn sound(commands: &Commands, track: TrackId) -> TrackRef {
    let snapshot = commands.captures().store().snapshot().expect("a snapshot");
    TrackRef { run: snapshot.closed.first().copied().expect("the clip's run"), track }
}

/// Selects 30 % to 50 % of the lane of `track` by a drag; where to right-click on the selection.
fn select(h: &mut Harness<'_, State>, track: TrackId) -> egui::Pos2 {
    let lane = h.state().panel.lane_rect(track).expect("the sound's lane");
    let x = |f: f32| lane.left() + lane.width() * f;
    drag(h, pos2(x(0.3), lane.center().y), pos2(x(0.5), lane.center().y));
    pos2(x(0.4), lane.center().y)
}

fn spectrum<'h>(h: &'h Harness<'_, State>) -> &'h SpectrumWidget {
    match &h.state().side {
        Some(Side::Spectrum(spectrum)) => spectrum,
        _ => panic!("a Spectrum view beside the timeline"),
    }
}

/// Checks the view shows the tone's peak at [TONE_HZ], half of full scale: -9 dBFS summed over its bins, over the
/// span selected alone.
fn shows_the_tone(h: &Harness<'_, State>, commands: &Commands) {
    assert_eq!(spectrum(h).error(), None);
    let shown = spectrum(h).spectrum().expect("a spectrum");
    let (bin, _) = shown.peak(0).expect("a peak");
    assert!((shown.frequency(bin) - TONE_HZ).abs() < shown.bin_width(), "at the tone: {} Hz", shown.frequency(bin));
    let power: f32 = shown.channels[0].iter().sum();
    assert!((sw_sound::level(power) + 9.03).abs() < 0.1, "a half-scale sine: {} dBFS", sw_sound::level(power));
    let selected = shared(h, commands).selection.range().expect("a span selected");
    assert_eq!(shown.span, selected, "over the selection alone");
    let seconds = shown.samples.get() as f64 / f64::from(RATE);
    assert!(seconds > 1.0 && seconds < f64::from(SECONDS), "a part of the clip: {seconds} s");
}

#[test]
fn analyse_span_opens_the_spectrum_of_the_selection() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, track) = opened_with(dir.path(), &tone());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
    let at = select(&mut h, track);
    right_click(&mut h, at);
    choose(&mut h, "Analyse span ⏵");
    choose(&mut h, "Spectrum");
    let input = sound(&commands, track);
    widget_opened(&mut h, &commands, (SPECTRUM_VIEW, "Spectrum"), &WidgetSourceOwned::Track(input));

    beside(&mut h, Side::Spectrum(Box::new(SpectrumWidget::on(input))));
    shows_the_tone(&h, &commands);
    h.snapshot_options("spectrum_of_span", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_spectrum_view_opened_first_follows_the_next_selection() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, track) = opened_with(dir.path(), &tone());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    beside(&mut h, Side::Spectrum(Box::default()));
    assert!(spectrum(&h).spectrum().is_none(), "nothing selected yet");

    select(&mut h, track);
    for _ in 0..64 {
        h.step();
        if spectrum(&h).spectrum().is_some() {
            break;
        }
    }
    shows_the_tone(&h, &commands);
}
