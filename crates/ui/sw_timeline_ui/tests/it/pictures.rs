//! The picture of a lane, the timeline, the Spectrum view and the XY view (TL-61): the export window lays the view out
//! again off screen and writes a PNG or an SVG where the person's dialog answered; closed, it writes nothing.

use crate::export::{SIZE, answer_with, chosen, closed, pick, ready, until, written};
use crate::session::TestSession;
use crate::sound::{RATE, opened_channels, opened_in, person_at_held};
use crate::span::right_click;
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::spectrum::{select, sound, tone};
use crate::views::beside;
use crate::{Side, State, harness_stepped, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::Path;
use sw_api_types::{SeriesChannel, TrackId, TrackPair};
use sw_spectrum_ui::SpectrumWidget;
use sw_timeline_ui::{TimelinePanel, XyWidget};
use ww_si::Nanos;

/// What a PNG file starts with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// What the picture small says it is.
const THUMB: &str = "Preview of the picture";

/// The timeline of a tone opened from `dir`: the window, its session and the sound's track.
fn timeline(dir: &Path) -> (Harness<'static, State>, TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.to_owned()));
    let track = opened_in(&commands, dir, RATE, &tone());
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (SIZE, 1.0 / 60.0));
    settle(&mut h);
    (h, commands, track)
}

/// Opens the export of the lane of `track` and turns it to the picture `view`.
fn open(h: &mut Harness<'static, State>, track: TrackId, view: &str) {
    open_menu(h, track);
    choose_far(h, "Export…");
    pick(h, "Picture");
    pick(h, view);
}

/// Makes a picture in `format` from the window just opened: the bytes of the file `to`.
fn made(h: &mut Harness<'static, State>, format: &str, to: &Path) -> Vec<u8> {
    until(h, "the picture chosen", |h| chosen(h, "Picture"));
    pick(h, format);
    written(h, to)
}

#[test]
fn a_lanes_menu_makes_a_png_of_the_timeline() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = timeline(dir.path());
    open(&mut h, track, "The timeline");
    let file = made(&mut h, "PNG", &dir.path().join("timeline.png"));
    assert!(file.starts_with(PNG), "a PNG");
}

#[test]
fn a_lanes_menu_makes_an_svg_of_the_timeline_that_says_where_it_is_from() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track) = timeline(dir.path());
    open(&mut h, track, "The timeline");
    let file = made(&mut h, "SVG", &dir.path().join("timeline.svg"));
    let svg = String::from_utf8(file).expect("text");
    assert!(svg.contains("<svg "), "{svg:.300}");
    let from = format!("Project: {}", commands.session_name());
    assert!(svg.contains(&from), "where it is from: {svg:.600}");
}

#[test]
fn the_spectrum_makes_a_picture_from_its_toolbar() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track) = timeline(dir.path());
    select(&mut h, track);
    beside(&mut h, Side::Spectrum(Box::new(SpectrumWidget::on(sound(&commands, track)))));
    h.run_steps(3);
    choose(&mut h, "Export…");
    pick(&mut h, "Picture");
    let file = made(&mut h, "PNG", &dir.path().join("spectrum.png"));
    assert!(file.starts_with(PNG), "a PNG");
}

#[test]
fn the_xy_view_makes_a_picture_from_its_menu() {
    // a square: each corner held for a quarter of the clip
    let corners = [[9_000, 9_000], [-9_000, 9_000], [-9_000, -9_000], [9_000, -9_000]];
    let frames: Vec<i64> = corners.into_iter().flat_map(|corner| std::iter::repeat_n(corner, 500)).flatten().collect();
    assert!(xy_picture(&frames).starts_with(PNG), "a PNG");
}

/// A path drawn over many passes ends in a picture too (TL-367): it waits for the whole of it.
#[test]
fn the_picture_of_a_long_path_waits_for_all_of_it() {
    let corners = [[9_000, 9_000], [-9_000, 9_000], [-9_000, -9_000], [9_000, -9_000]];
    let frames: Vec<i64> = std::iter::repeat_n(corners, 150_000).flatten().flatten().collect();
    assert!(xy_picture(&frames).starts_with(PNG), "a PNG");
}

/// The PNG that the menu of an XY view over a stereo clip of `frames` makes.
fn xy_picture(frames: &[i64]) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.path().to_owned()));
    let track = opened_channels(&commands, dir.path(), (RATE, 2), frames, Nanos::new(0));
    let run = sound(&commands, track).run;
    let channel = |channel| SeriesChannel { run, track, channel };
    let mut h = harness_stepped(commands, TimelinePanel::default(), (SIZE, 1.0 / 60.0));
    settle(&mut h);
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(TrackPair { x: channel(0), y: channel(1) }))));
    until(&mut h, "the whole path", |h| h.query_by_label_contains("the path: ").is_none());
    h.run_steps(3);
    let at = match &h.state().side {
        Some(Side::Xy(xy)) => xy.screen_of(0).expect("drawn"),
        _ => panic!("an XY view beside the timeline"),
    };
    right_click(&mut h, at);
    choose(&mut h, "Export…");
    until(&mut h, "the picture small", |h| h.query_by_label(THUMB).is_some());
    made(&mut h, "PNG", &dir.path().join("xy.png"))
}

#[test]
fn a_lane_s_picture_is_of_that_lane_over_the_span_chosen() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track) = timeline(dir.path());
    let window = |h: &Harness<'static, State>| h.state().panel.window().map(|window| (window.start().get(), window.end().get()));
    let before = window(&h);
    open(&mut h, track, "This lane");
    pick(&mut h, "All");
    until(&mut h, "the picture small", |h| h.query_by_label(THUMB).is_some());
    h.run_steps(3);
    h.snapshot_options("export_lane_picture", &sw_ui_testkit::snapshot_options());
    let svg = String::from_utf8(made(&mut h, "SVG", &dir.path().join("lane.svg"))).expect("text");
    let lane = commands.captures().store().described(sound(&commands, track).run).expect("described");
    assert!(!lane.tracks.is_empty() && svg.contains(&format!("Lane: {}", sw_sound::LABEL)), "{svg:.900}");
    assert!(svg.contains("Session time: 0."), "the span is said: {svg:.900}");
    assert_eq!(window(&h), before, "the timeline on screen stays where it was");
}

#[test]
fn a_window_closed_writes_nothing() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = timeline(dir.path());
    let to = dir.path().join("timeline.png");
    answer_with(&h, &to);
    open(&mut h, track, "The timeline");
    choose(&mut h, "Browse…");
    h.run_steps(5);
    until(&mut h, "an export that can start", |h| ready(h, "Export"));
    choose(&mut h, "Close");
    closed(&mut h);
    assert!(!to.exists(), "nothing written");
}
