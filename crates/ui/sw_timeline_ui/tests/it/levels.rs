//! The colours a spectrogram starts with (TL-304): from the levels of its data, so that noise is dark and a signal
//! stands out, whatever was recorded.

use std::f64::consts::TAU;
use std::num::{NonZeroU16, NonZeroU32};

use egui::{Rect, Vec2};
use egui_kittest::Harness;
use sw_api_types::TrackId;
use sw_capture::eventfull_store::SeriesWriter;
use sw_capture::{Capture, SeriesTrack, Tick, TickSpan, TrackHints};
use sw_timeline_ui::TimelinePanel;
use ww_si::Magnitude;
use ww_tape::Element;

use crate::record::Bench;
use crate::session::TestSession;
use crate::sound::{opened_at, person_at_held};
use crate::sound_card::reaches;
use crate::spectrogram::{choose, computed, open_menu};
use crate::{State, harness_of, settle};

/// The sample rate of the sounds.
const RATE: u32 = 8000;

/// How long a test's data is, in seconds, unless it says.
const SECONDS: usize = 20;

/// The mean brightness, of 255, that noise stays under; a tone is brighter by as much.
const DARK: f64 = 40.0;

/// How much brighter noise may get while a recording goes on, of 255.
const STEADY: f64 = 2.0;

/// White noise of a triangular distribution, from -1 to 1: the same in each run.
fn noise() -> impl Iterator<Item = f64> {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        f64::from(u32::try_from(state >> 32).expect("32 bits")) / f64::from(u32::MAX) - 0.5
    };
    std::iter::repeat_with(move || next() + next())
}

/// Sample `k` of a tone of `hertz` at `rate`.
fn tone(k: usize, rate: u32, hertz: f64) -> f64 {
    (TAU * hertz * k as f64 / f64::from(rate)).sin()
}

/// `seconds` of noise of a few steps of a 16-bit sample, with a tone in the third quarter.
fn quiet(seconds: usize) -> Vec<f64> {
    let count = seconds * RATE as usize;
    let sounds = count / 2..count * 3 / 4;
    noise()
        .take(count)
        .enumerate()
        .map(|(k, n)| 3.0 * n + if sounds.contains(&k) { 6000.0 * tone(k, RATE, 1000.0) } else { 0.0 })
        .collect()
}

fn samples<T: TryFrom<i64>>(of: &[f64]) -> Vec<T> {
    let whole = |v: &f64| T::try_from(v.round().clamp(-32768.0, 32767.0) as i64).ok().expect("16 bits hold it");
    of.iter().map(whole).collect()
}

/// A spectrogram's lane as drawn.
struct Lane {
    /// The window's pixels, 4 bytes each, row by row.
    pixels: Vec<u8>,
    /// The window's width in pixels.
    width: usize,
    rect: Rect,
}

impl Lane {
    /// The lane of `track` in the window's last frame.
    fn of(h: &mut Harness<'_, State>, track: TrackId) -> Self {
        settle(h);
        assert_eq!(h.state().panel.error(), None);
        let rect = h.state().panel.lane_rect(track).expect("its lane draws");
        let image = h.render().expect("the window renders");
        Self { width: image.width() as usize, pixels: image.into_raw(), rect }
    }

    /// The mean brightness, of 255, of the part of the lane `across` its time and `up` its height from the top, both
    /// from 0 to 1.
    fn brightness(&self, across: (f32, f32), up: (f32, f32)) -> f64 {
        let part = Rect::from_min_max(self.rect.lerp_inside(Vec2::new(across.0, up.0)), self.rect.lerp_inside(Vec2::new(across.1, up.1)));
        let (mut sum, mut count) = (0.0, 0.0);
        for row in self.pixels.chunks_exact(4 * self.width).take(part.bottom() as usize).skip(part.top() as usize) {
            for pixel in row.chunks_exact(4).take(part.right() as usize).skip(part.left() as usize) {
                sum += pixel.iter().zip([0.2126, 0.7152, 0.0722]).map(|(v, weight)| weight * f64::from(*v)).sum::<f64>();
                count += 1.0;
            }
        }
        assert!(count > 0.0, "{part:?} holds pixels");
        sum / count
    }

    /// Asserts that noise is dark in the second quarter of the lane, and that the tone of 1 kHz of its third stands
    /// out.
    #[track_caller]
    fn assert_stands_out(&self, what: &str) {
        let noise = self.brightness((0.15, 0.35), (0.1, 0.6));
        let tone = self.brightness((0.55, 0.68), (0.72, 0.78));
        assert!(noise < DARK, "{what}: noise is as bright as {noise:.0}");
        assert!(tone > noise + DARK, "{what}: the tone is as bright as {tone:.0}, noise as {noise:.0}");
    }
}

/// Computes the spectrogram of `input` from its lane's menu, as a person does; its lane.
fn lane_of(commands: &TestSession, input: TrackId) -> Lane {
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, input);
    choose(&mut h, "Spectrogram");
    let output = computed(&mut h, commands).output.track;
    Lane::of(&mut h, output)
}

/// The lane of the spectrogram of a sound file of `sound`.
fn of_sound(sound: &[f64]) -> Lane {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, track) = opened_at(dir.path(), RATE, &samples::<i64>(sound));
    lane_of(&commands, track)
}

/// Begins a run with a 16-bit series of `scale` and shows its first `seconds`: the run, the series' writer, its track.
fn series(commands: &TestSession, scale: Magnitude, seconds: usize) -> (Capture, SeriesWriter, TrackId) {
    let mut capture = commands.captures().begin(1).expect("a run");
    let shape = SeriesTrack {
        label: "adc",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale,
    };
    let (track, series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    let captures = commands.captures();
    let end = Tick(1_000_000_000 * i64::try_from(seconds).expect("a few"));
    let span = TickSpan::new(Tick(0), end).expect("in order");
    captures.show_over(capture.id(), &[track], (captures.clock().key(), span)).expect("shown");
    (capture, series, track)
}

/// A quiet sound's noise is dark and its tone bright, as in the task's picture (TL-304); a short one's and a loud
/// one's too, and those of a sound that begins with digital silence.
#[test]
fn noise_is_dark_and_a_tone_stands_out() {
    of_sound(&quiet(SECONDS)).assert_stands_out("quiet");
    of_sound(&quiet(1)).assert_stands_out("short");
    let count = SECONDS * RATE as usize;
    let loud: Vec<f64> = noise().take(count).enumerate().map(|(k, n)| 8000.0 * n + 14000.0 * tone(k, RATE, 1000.0)).collect();
    of_sound(&loud).assert_stands_out("loud");
    let mut silent_first = quiet(SECONDS);
    silent_first[..RATE as usize].fill(0.0);
    of_sound(&silent_first).assert_stands_out("silent first");
    let mut gaps = quiet(SECONDS);
    for gap in gaps.chunks_mut(RATE as usize / 2).step_by(4) {
        gap.fill(0.0);
    }
    of_sound(&gaps).assert_stands_out("silence between");
}

/// Noise with nothing else is dark: its few decibels don't take every colour.
#[test]
fn noise_alone_is_dark() {
    let hiss: Vec<f64> = noise().take(SECONDS * RATE as usize).map(|n| 3.0 * n).collect();
    let bright = of_sound(&hiss).brightness((0.1, 0.9), (0.05, 0.95));
    assert!(bright < DARK, "noise alone is as bright as {bright:.0}");
}

/// Digital silence is dark all over, and so is a pure tone but for its line.
#[test]
fn silence_and_the_background_of_a_pure_tone_are_dark() {
    let count = SECONDS * RATE as usize;
    let silence = of_sound(&vec![0.0; count]).brightness((0.1, 0.9), (0.05, 0.95));
    assert!(silence < DARK, "silence is as bright as {silence:.0}");
    let pure: Vec<f64> = (0..count).map(|k| 30_000.0 * tone(k, RATE, 1000.0)).collect();
    of_sound(&pure).assert_stands_out("a pure tone");
}

/// The levels of a voltage are as good as a sound's: an ADC's 0.1 mV steps on 1.65 V.
#[test]
fn a_voltages_noise_is_dark_and_its_tone_stands_out() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let (capture, mut series, track) = series(&commands, Magnitude::new(1, 1, -4, 0, 0), 10);
    let volts: Vec<f64> = quiet(10).iter().map(|v| 16_500.0 + v / 4.0).collect();
    series.push_samples(&samples::<i16>(&volts)).expect("written");
    drop(series);
    capture.close().expect("closed");
    lane_of(&commands, track).assert_stands_out("a voltage");
}

/// The spectrogram of a recording that goes on keeps its colours: noise is dark from the first second on, before a
/// signal, as it comes and after it, and doesn't get brighter again by much.
#[test]
fn a_live_recordings_colours_stay_as_a_signal_comes() {
    let bench = Bench::new();
    let (_capture, mut series, track) = series(&bench.commands, Magnitude::ONE, 10);
    let second = RATE as usize;
    let sounds = 4 * second..5 * second;
    let all: Vec<f64> = noise()
        .take(10 * second)
        .enumerate()
        .map(|(k, n)| 3.0 * n + if sounds.contains(&k) { 6000.0 * tone(k, RATE, 1000.0) } else { 0.0 })
        .collect();
    let (first, rest) = all.split_at(2 * second);
    series.push_samples(&samples::<i16>(first)).expect("written");
    let mut h = harness_of(bench.commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, track);
    choose(&mut h, "Spectrogram");
    let mut seen = vec![noise_after(&mut h, &bench, first.len())];
    for (more, held) in rest.chunks(second / 2).zip((first.len() + second / 2..).step_by(second / 2)) {
        series.push_samples(&samples::<i16>(more)).expect("written");
        seen.push(noise_after(&mut h, &bench, held));
    }
    // a louder sound may darken it at once, nothing brightens it by much
    let mut darkest = f64::MAX;
    let rise = seen.iter().fold(0.0_f64, |rise, v| {
        darkest = darkest.min(*v);
        rise.max(v - darkest)
    });
    assert!(
        seen.iter().all(|v| *v < DARK) && rise < STEADY,
        "the brightness of the second second's noise, step by step: {seen:.0?}"
    );
}

/// The brightness of the second second's noise once the one spectrogram holds the time steps of `held` samples.
fn noise_after(h: &mut Harness<'_, State>, bench: &Bench, held: usize) -> f64 {
    let held = u64::try_from(held).expect("a few");
    let (one, _) = reaches(bench, held, false);
    Lane::of(h, one.output.track).brightness((0.08, 0.14), (0.1, 0.6))
}
