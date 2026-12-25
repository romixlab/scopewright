//! "Picture…" of the timeline, the Spectrum view and the XY view (TL-61): the window lays the view out again off screen
//! and writes a PNG or an SVG where the person's dialog answered; closed, it writes nothing.

use crate::session::TestSession;
use crate::sound::{RATE, opened_channels, opened_in, person_at_held};
use crate::span::right_click;
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::spectrum::{select, sound, tone};
use crate::views::beside;
use crate::{Side, State, harness_stepped, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api_types::{SeriesChannel, TrackId, TrackPair};
use sw_export_ui::SavePicker;
use sw_timeline_ui::{SpectrumWidget, TimelinePanel, XyWidget};
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// Room for the whole picture window.
const SIZE: [f32; 2] = [1100.0, 900.0];
/// Against a hang only: the view is laid out over several frames, then drawn and written on other threads.
const FRAMES_MAX: usize = 2_000;
/// What a PNG file starts with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The entry in a lane's menu.
const OF_TIMELINE: &str = "Picture of the timeline…";

/// Answers the save dialog with one path.
struct Answers(PathBuf);

impl SavePicker for Answers {
    fn save(&self, _suggested: PathBuf, _label: String, _extension: String) -> BoxFuture<'static, Option<PathBuf>> {
        let path = self.0.clone();
        Box::pin(async move { Some(path) })
    }
}

/// The timeline of a tone opened from `dir`: the window, its session and the sound's track.
fn timeline(dir: &Path) -> (Harness<'static, State>, TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.to_owned()));
    let track = opened_in(&commands, dir, RATE, &tone());
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (SIZE, 1.0 / 60.0));
    settle(&mut h);
    (h, commands, track)
}

/// Steps until `done` holds.
fn until(h: &mut Harness<'static, State>, what: &str, done: impl Fn(&Harness<'static, State>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    let shown: Vec<_> = h.root().children_recursive().filter_map(|node| node.accesskit_node().label()).collect();
    panic!("never: {what}; shown: {shown:?}");
}

/// Makes a picture in `format` from the window just opened: the bytes of the file `to`.
fn made(h: &mut Harness<'static, State>, format: &str, to: &Path) -> Vec<u8> {
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(to.to_owned())));
    until(h, "the picture window", |h| h.query_by_label("Light for paper").is_some());
    choose(h, format);
    choose(h, "Browse…");
    h.run_steps(5);
    choose(h, "Export");
    // the window closes by itself once the file is whole; while it works it shows no choices, only a cancel
    until(h, "the window closed", |h| {
        h.query_by_label("Light for paper").is_none() && h.query_by_label("Cancel export").is_none()
    });
    std::fs::read(to).expect("the file")
}

#[test]
fn a_lanes_menu_makes_a_png_of_the_timeline() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = timeline(dir.path());
    open_menu(&mut h, track);
    choose_far(&mut h, OF_TIMELINE);
    let file = made(&mut h, "PNG", &dir.path().join("timeline.png"));
    assert!(file.starts_with(PNG), "a PNG");
}

#[test]
fn a_lanes_menu_makes_an_svg_of_the_timeline_that_says_where_it_is_from() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track) = timeline(dir.path());
    open_menu(&mut h, track);
    choose_far(&mut h, OF_TIMELINE);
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
    choose(&mut h, "Picture…");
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
    choose(&mut h, "Picture…");
    made(&mut h, "PNG", &dir.path().join("xy.png"))
}

#[test]
fn a_window_closed_writes_nothing() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = timeline(dir.path());
    let to = dir.path().join("timeline.png");
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(to.clone())));
    open_menu(&mut h, track);
    choose_far(&mut h, OF_TIMELINE);
    until(&mut h, "the picture window", |h| h.query_by_label("Light for paper").is_some());
    choose(&mut h, "Browse…");
    h.run_steps(5);
    choose(&mut h, "Close");
    until(&mut h, "the window closed", |h| h.query_by_label("Light for paper").is_none());
    assert!(!to.exists(), "nothing written");
}
