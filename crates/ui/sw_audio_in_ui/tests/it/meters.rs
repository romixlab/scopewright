//! The level bars of the recording fold: they follow the card's live stream and move in every frame, not at the pace
//! the panel reads the card. The tests set egui's time themselves.

use crate::{AT_96K, Bench, click, db, until};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use sw_audio_in::Act;
use sw_audio_in_ui::AudioInPanel;

/// The time of a frame at 60 Hz, in seconds.
const FRAME: f64 = 1.0 / 60.0;

/// The most a peak falls in a frame, in dB: 24 dB a second, and room for rounding.
const FALL_MAX: f64 = 24.0 * FRAME + 0.01;

/// The peak the bar of the first channel shows, in dBFS; `None` while no bar shows.
fn peak(h: &Harness<'_, AudioInPanel>) -> Option<f64> {
    h.query_by_label("Level of channel 1")?.accesskit_node().numeric_value()
}

/// The panel of a card that records with its gain at `gain`, its bar showing the signal.
fn recording(bench: &Bench, gain: f32) -> Harness<'static, AudioInPanel> {
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = bench.panel();
    click(&mut h, "Record");
    bench.act(Act::Gain { gain: db(gain), channel: None });
    let shown = f64::from(gain);
    until(&mut h, "the bar shows the signal", |h| {
        peak(h).is_some_and(|peak| (shown - 7.0..shown + 0.1).contains(&peak))
    });
    h
}

#[test]
fn a_bar_follows_the_live_stream_between_two_reads_of_the_card() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = recording(&bench, -60.0);

    // egui's time stands still from here, so no read on a timer comes due
    let now = h.ctx.input(|input| input.time);
    h.input_mut().time = Some(now);
    h.step();
    bench.act(Act::Gain { gain: db(0.0), channel: None });
    until(&mut h, "the bar rises with the signal", |h| {
        h.ctx.input(|input| input.time) > now || peak(h).is_some_and(|peak| peak > -7.0)
    });
    assert_eq!(h.ctx.input(|input| input.time), now, "the time stood still");
}

#[test]
fn a_bar_falls_a_little_in_every_frame_once_the_signal_drops() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = recording(&bench, 0.0);

    let mut now = h.ctx.input(|input| input.time);
    let mut last = peak(&h).expect("the bar shows");
    let mut frame = |h: &mut Harness<'static, AudioInPanel>| {
        now += FRAME;
        h.input_mut().time = Some(now);
        h.step();
        peak(h).expect("the bar shows")
    };
    bench.act(Act::Gain { gain: db(-60.0), channel: None });
    while last > -7.0 {
        last = frame(&mut h);
    }
    while last > -50.0 {
        let next = frame(&mut h);
        let fell = last - next;
        assert!(fell > 0.0 && fell < FALL_MAX, "from {last} to {next} dBFS in a frame");
        last = next;
    }
}
