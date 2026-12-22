//! Analyses read any series of numbers, whatever made it (TL-307): a channel split off a sound and a plain 16-bit
//! series take a spectrogram, a Spectrum view and an XY view as a sound does. The Spectrum view computes the run and
//! the track that the selection covers, and the XY view draws the runs of its pair there.

use crate::session::TestSession;
use crate::sound::{opened_channels, person_at_held};
use crate::span::right_click;
use crate::spectrogram::{choose, computed, computed_n, open_menu};
use crate::spectrum::select;
use crate::split::split;
use crate::views::{beside, opened_from, widget_opened};
use crate::{Side, State, harness_of, harness_stepped, settle};
use egui_kittest::Harness;
use eventfull_view::Selection;
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair, TrackRef};
use sw_capture::{SeriesTrack, Tick, TickSpan, TrackHints};
use sw_timeline_ui::{SPECTRUM_VIEW, SpectrumWidget, TimelinePanel, XY_VIEW, XyWidget};
use ww_si::{Magnitude, Nanos};
use ww_tape::Element;

/// Samples a second of every series here.
const RATE: u32 = 8_000;
/// A second on the session's clock.
const SECOND_NS: i64 = 1_000_000_000;

/// A window that shows every lane of the split sound and its results.
const TALL: [f32; 2] = [900.0, 900.0];

/// `seconds` of a sine of `hertz` at half of the 16-bit full scale.
fn tone(hertz: f64, seconds: u32) -> impl Iterator<Item = i16> {
    let step = std::f64::consts::TAU * hertz / f64::from(RATE);
    (0..RATE * seconds).map(move |k| ((step * f64::from(k)).sin() * f64::from(i16::MAX) * 0.5).round() as i16)
}

/// Writes a run of one second with the 16-bit series `label` from `at`: a tone of `hertz`.
fn recorded(commands: &TestSession, label: &str, (nonce, at, hertz): (u64, i64, f64)) -> TrackRef {
    let mut capture = commands.captures().begin(nonce).expect("a run");
    let shape = SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (track, mut series) = capture.add_series(&shape, Tick(at), TrackHints::default()).expect("a track");
    series.push_samples(&tone(hertz, 1).collect::<Vec<i16>>()).expect("written");
    drop(series);
    let run: RunId = capture.id();
    capture.close().expect("closed");
    let captures = commands.captures();
    let span = TickSpan::new(Tick(at), Tick(at + SECOND_NS)).expect("in order");
    captures.show_over(run, &[track], (captures.clock().key(), span)).expect("shown");
    TrackRef { run, track }
}

/// Selects `track` from `from` for one second and steps until the view beside the timeline has its spectrum; the
/// frequency of the view's peak, in hertz.
fn peak_of(h: &mut Harness<'_, State>, commands: &TestSession, (track, from): (TrackId, i64)) -> f64 {
    let span = TickSpan::new(Tick(from), Tick(from + SECOND_NS)).expect("in order");
    let context = sw_timeline_ui::view_context(&h.ctx, commands.captures().clock().key());
    context.update(|shared| shared.selection = Selection::range_on(span, [track])).expect("selected");
    h.run_steps(4);
    let Some(Side::Spectrum(view)) = &h.state().side else {
        panic!("a Spectrum view")
    };
    assert_eq!(view.error(), None);
    let shown = view.spectrum().expect("a spectrum");
    assert!(shown.span.start() >= Tick(from) && shown.span.end() <= Tick(from + SECOND_NS), "{:?}", shown.span);
    shown.frequency(shown.peak(0).expect("a peak").0)
}

#[test]
fn the_spectrum_view_follows_the_selection_to_a_later_run_and_to_another_track() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let first = recorded(&commands, "adc", (1, SECOND_NS, 500.0));
    let second = recorded(&commands, "adc", (2, 4 * SECOND_NS, 1_000.0));
    let other = recorded(&commands, "current", (3, 7 * SECOND_NS, 2_000.0));
    assert_eq!(first.track, second.track, "a restarted recording goes on with its track");
    assert_ne!(first.track, other.track);
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    beside(&mut h, Side::Spectrum(Box::new(SpectrumWidget::on(first))));
    for (track, from, hertz) in [
        (first.track, SECOND_NS, 500.0),
        (second.track, 4 * SECOND_NS, 1_000.0),
        (other.track, 7 * SECOND_NS, 2_000.0),
        (first.track, SECOND_NS, 500.0),
    ] {
        let peak = peak_of(&mut h, &commands, (track, from));
        assert!((peak - hertz).abs() < 4.0, "{hertz} Hz was selected, {peak} Hz is shown");
    }
}

/// Steps after `selection` is made; the name of the path the XY view beside the timeline draws, and its first tick.
fn xy_after(h: &mut Harness<'_, State>, commands: &TestSession, selection: Selection) -> (String, Option<Tick>) {
    let context = sw_timeline_ui::view_context(&h.ctx, commands.captures().clock().key());
    context.update(|shared| shared.selection = selection).expect("selected");
    h.run_steps(4);
    let Some(Side::Xy(xy)) = &h.state().side else {
        panic!("an XY view")
    };
    assert_eq!(xy.error(), None);
    let layer = xy.path().expect("the path read");
    assert_eq!(layer.path.len(), RATE as usize, "a point per sample of one run");
    (layer.name.clone(), layer.path.tick(0))
}

#[test]
fn the_xy_view_follows_the_selection_to_a_later_run_of_its_pair() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let mut nonce = 0;
    let mut both = |at: i64| {
        ["across", "up"].map(|label| {
            nonce += 1;
            recorded(&commands, label, (nonce, at, 500.0))
        })
    };
    let [first, second] = [SECOND_NS, 4 * SECOND_NS].map(&mut both);
    let other = recorded(&commands, "other", (9, 4 * SECOND_NS, 500.0));
    assert_eq!([first[0].track, first[1].track], [second[0].track, second[1].track], "restarted on their tracks");
    let channel = |of: TrackRef| SeriesChannel { run: of.run, track: of.track, channel: 0 };
    let pair = TrackPair { x: channel(first[0]), y: channel(first[1]) };
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));

    let name = "across against up".to_owned();
    let over = |from: i64, to: i64, track| Selection::range_on(TickSpan::new(Tick(from), Tick(to)).expect("in order"), [track]);
    let later = over(4 * SECOND_NS, 5 * SECOND_NS, first[1].track);
    let earlier = over(SECOND_NS, 2 * SECOND_NS, first[0].track);
    let elsewhere = over(4 * SECOND_NS, 5 * SECOND_NS, other.track);
    let most_later = over(SECOND_NS + SECOND_NS / 2, 5 * SECOND_NS, first[0].track);
    for (selection, starts, why) in [
        (Selection::default(), SECOND_NS, "the runs it was opened on before a selection"),
        (later, 4 * SECOND_NS, "the later runs once selected"),
        (Selection::default(), 4 * SECOND_NS, "a cleared selection keeps them"),
        (earlier, SECOND_NS, "back"),
        (elsewhere, SECOND_NS, "a selection of another lane changes nothing"),
        (most_later, 4 * SECOND_NS, "of two runs, the one with more of the selection"),
    ] {
        assert_eq!(xy_after(&mut h, &commands, selection), (name.clone(), Some(Tick(starts))), "{why}");
    }
}

#[test]
fn a_channel_split_off_a_sound_takes_a_spectrogram_a_spectrum_and_an_xy_view() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let frames: Vec<i64> = tone(500.0, 4)
        .zip(tone(1_000.0, 4))
        .flat_map(|(left, right)| [i64::from(left), i64::from(right)])
        .collect();
    let track = opened_channels(&commands, dir.path(), (RATE, 2), &frames, Nanos::new(0));
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    settle(&mut h);
    open_menu(&mut h, track);
    choose(&mut h, "Operators ⏵");
    choose(&mut h, "Split channels");
    h.step();
    let made = split(&commands, 2);
    settle(&mut h);
    let [left, right] = [0, 1].map(|n| made[n].output);
    assert_ne!(left.run, right.run, "each channel has a run of its own");

    let pair = TrackPair {
        x: SeriesChannel { run: left.run, track: left.track, channel: 0 },
        y: SeriesChannel { run: right.run, track: right.track, channel: 0 },
    };
    let name = format!("{} · channel 2 (own track)", sw_sound::LABEL);
    opened_from(
        &mut h,
        &commands,
        (left.track, &["Analyse ⏵", "XY with ⏵", name.as_str()]),
        (XY_VIEW, "XY view"),
        &WidgetSourceOwned::Pair(pair),
    );
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    let Some(Side::Xy(xy)) = &h.state().side else {
        panic!("an XY view")
    };
    assert_eq!(xy.error(), None);
    assert_eq!(xy.path().expect("the path read").path.len(), 4 * RATE as usize, "a point per sample");

    h.state_mut().side = None;
    settle(&mut h);
    let at = select(&mut h, right.track);
    right_click(&mut h, at);
    choose(&mut h, "Analyse span ⏵");
    choose(&mut h, "Spectrum");
    widget_opened(&mut h, &commands, (SPECTRUM_VIEW, "Spectrum"), &WidgetSourceOwned::Track(right));

    beside(&mut h, Side::Spectrum(Box::new(SpectrumWidget::on(right))));
    let peak = peak_of(&mut h, &commands, (right.track, SECOND_NS));
    assert!((peak - 1_000.0).abs() < 4.0, "the right channel's tone: {peak} Hz");
    h.state_mut().side = None;
    settle(&mut h);
    open_menu(&mut h, right.track);
    choose(&mut h, "Analyse ⏵");
    choose(&mut h, "Spectrogram");
    let info = computed(&mut h, &commands);
    assert_eq!(info.input, right);
    assert!(h.state().panel.lane_rect(info.output.track).is_some(), "the heat map is drawn");
}

#[test]
fn a_spectrogram_covers_every_run_of_a_restarted_recording() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let runs = [(1, SECOND_NS, 500.0), (2, 4 * SECOND_NS, 1_000.0)].map(|run| recorded(&commands, "adc", run));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, runs[0].track);
    choose(&mut h, "Analyse ⏵");
    choose(&mut h, "Spectrogram");
    let parts: [_; 2] = computed_n(&mut h, &commands);
    for run in runs {
        let part = parts.iter().find(|part| part.input == run).expect("a part per run");
        assert!(part.steps.get() > 0, "{part:?}");
    }
    assert_eq!(parts[0].output.track, parts[1].output.track, "on one lane");
}
