//! A lane as a video (PLAT-83): the choices of the window become the scene and the way it is drawn, what cannot be is off
//! and says why, and the job that draws it is told of and stopped.

use egui::accesskit::{Role, Toggled};
use egui::{Ui, vec2};
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use egui_kittest::wgpu::{create_render_state, default_wgpu_setup};
use egui_kittest::{Harness, Node};
use egui_wgpu::RendererOptions;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::sw_api_types::ww_si::{Count, Nanos, Percent};
use sw_api::sw_api_types::{DataPathOwned, RunId, SeriesChannel, SessionTime, TimeRange, TrackId, TrackPair, cut_text};
use sw_api::sw_capture_api::{MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind};
use sw_api::sw_picture_api::video::{ClipEnd, ClipId, Rendering, SceneOwned, SceneSound, Speed};
use sw_api::sw_picture_api::{LanePicture, PictureError};
use sw_commands::{Commands, FilmWanted, Limits, RenderWanted, SettledTasks, Videographer};
use sw_export_ui::{
    DrawsPicture, ExportRequest, ExportSource, ExportWindows, FilmView, First, PictureOf, PictureRequest, PictureView, Readiness,
    RenderState, RunChoice, ViewSpans,
};
use sw_panels::{Api, Home};
use sw_session_host::{Clock as _, SystemClock};
use sw_video::ClipTeller;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;

/// Room for the whole window.
const SIZE: egui::Vec2 = vec2(1100.0, 900.0);
/// Against a hang only: a call answers within a few frames.
const FRAMES_MAX: usize = 500;

/// The app that draws films: it keeps what it is asked for and never ends one.
#[derive(Default)]
struct Drawing(Mutex<Vec<(RenderWanted, ClipTeller)>>);

impl Drawing {
    /// The scene, the way it is drawn and whether its job was stopped, of the one film asked for.
    fn asked(&self) -> Option<(SceneOwned, Rendering, bool)> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(held.len() <= 1, "one click asks for one film");
        held.first().map(|(wanted, _)| (wanted.scene.clone(), wanted.how, wanted.stop.asked()))
    }
}

impl Videographer for Drawing {
    fn film(&self, _wanted: FilmWanted, _teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>> {
        Box::pin(async { Err(PictureError::Hidden) })
    }

    fn stop(&self, _clip: ClipId, _end: ClipEnd) {}

    fn render(&self, wanted: RenderWanted, teller: ClipTeller) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push((wanted, teller));
    }
}

/// A view that draws nothing.
struct Blank;

impl DrawsPicture for Blank {
    fn begin(&mut self, _of: PictureOf) -> Result<(), String> {
        Ok(())
    }

    fn draw(&mut self, _ui: &mut Ui, _state: &RenderState) -> Readiness {
        Readiness::Ready
    }
}

/// The windows of a view, as a panel keeps them.
struct Window {
    windows: ExportWindows,
    api: Api,
    home: Home,
}

type Shown = Harness<'static, Window>;

fn at(seconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(seconds * 1_000_000_000))
}

fn range(from: i64, to: i64) -> TimeRange {
    TimeRange { start: at(from), end: at(to) }
}

/// A session with a lane recorded from 0 to 10 s, the app that draws its films, and the window that exports the lane as
/// `change` leaves the request.
struct Bench {
    h: Shown,
    drawing: Arc<Drawing>,
    track: TrackId,
    /// Another lane, offered as a sound.
    hum: TrackId,
    _folder: tempfile::TempDir,
}

impl Bench {
    fn new(change: impl FnOnce(&mut ExportRequest)) -> Self {
        Self::on(Some(create_render_state(default_wgpu_setup(), RendererOptions::default())), change)
    }

    /// In a window that draws with `gpu`.
    fn on(gpu: Option<RenderState>, change: impl FnOnce(&mut ExportRequest)) -> Self {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let tasks = Arc::new(SettledTasks::new());
        let commands = session(folder.path(), tasks.clone());
        let drawing = Arc::new(Drawing::default());
        commands.use_videographer(drawing.clone());
        let [track, hum] = [lane(&commands), lane(&commands)];
        let mut request = request(track, hum);
        change(&mut request);
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let api = commands.caller().promises(runtime.clone());
        let home = Home::of(&sw_panels::context(commands, runtime, (egui::Context::default(), gpu)));
        let mut window = Window { windows: ExportWindows::default(), api, home };
        window.windows.open(request, Box::new(Blank));
        let draw = |window: &mut Window, ui: &mut Ui| window.windows.show(ui.ctx(), (&window.api, &window.home));
        let h = sw_ui_testkit::settled_with(SIZE, (manual, tasks), draw, window);
        let mut bench = Self { h, drawing, track, hum, _folder: folder };
        until(&mut bench.h, "the kinds", |h| choice(h, "Video").is_some());
        bench
    }

    /// The film the app was asked for once Export is clicked.
    fn exported(&mut self) -> (SceneOwned, Rendering) {
        until(&mut self.h, "a video that can be made", |h| ready(h, "Export"));
        // the choices grow the window: the click goes where the button stands then
        self.h.run_steps(3);
        self.h.get_by_label("Export").click();
        let drawing = self.drawing.clone();
        until(&mut self.h, "the film asked for", |_| drawing.asked().is_some());
        let (scene, how, _) = self.drawing.asked().expect("it was asked for");
        (scene, how)
    }
}

/// A session whose films go under `folder`.
fn session(folder: &Path, tasks: Arc<SettledTasks>) -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("ada", ActorSettings::default(), clock.now()).expect("the person joins");
    let folders = sw_paths::Folders::under(folder.to_owned());
    Commands::on_files(Arc::new(actors), clock, tasks, folders, [7; 16], Limits::default()).expect("a session on files")
}

/// A lane of `commands` with a mark at its start and one at its end.
fn lane(commands: &Commands) -> TrackId {
    let caller = commands.caller();
    let track = NewTrackOwned {
        name: cut_text("marks"),
        kind: TrackKind::Points,
        unit: cut_text(""),
        sampled: None,
    };
    let tracks = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![track]).expect("one") };
    let made = block_on(caller.capture().create_tracks(&caller.cx(), tracks)).expect("made");
    let track = *made.first().expect("one");
    let mark = |at| MadeItemOwned { at, end: None, value: MadeValueOwned::Text(cut_text("mark")) };
    let marks = MaxLen::new(vec![mark(at(0)), mark(at(10))]).expect("two");
    block_on(caller.capture().append(&caller.cx(), track, marks)).expect("they fit");
    track.track
}

/// What the lane `track`, a sound of 10 s, offers in a project where `hum` is one too.
fn request(track: TrackId, hum: TrackId) -> ExportRequest {
    ExportRequest {
        sources: vec![ExportSource {
            name: "Hall".to_owned(),
            whats: Vec::new(),
            channels: Vec::new(),
            is_sound: true,
            sounds: vec![(hum, "Hum".to_owned())],
            runs: vec![RunChoice { name: None, span: range(0, 10) }],
        }],
        picture: PictureRequest {
            views: vec![PictureView {
                label: "This lane",
                about: "The lane alone",
                title: "Hall".to_owned(),
                facts: Vec::new(),
                points: vec2(480.0, 240.0),
                no_span: None,
                extent: None,
            }],
        },
        first: First::Picture,
        spans: ViewSpans {
            selection: Ok(range(2, 6)),
            about_selection: "The span selected",
            visible: Ok(range(0, 10)),
        },
        no_data: None,
        film: Ok(FilmView::Lane(track)),
    }
}

/// Steps until `done` holds.
fn until(h: &mut Shown, what: &str, done: impl Fn(&Shown) -> bool) {
    for _ in 0..FRAMES_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    let shown: Vec<_> = h.root().children_recursive().filter_map(|node| node.accesskit_node().label()).collect();
    panic!("never: {what}; shown: {shown:?}");
}

/// The choice `label` of the window.
fn choice<'h>(h: &'h Shown, label: &'h str) -> Option<Node<'h>> {
    h.query_all_by_label(label).find(|node| node.accesskit_node().toggled().is_some())
}

fn chosen(h: &Shown, label: &str) -> bool {
    choice(h, label).is_some_and(|node| node.accesskit_node().toggled() == Some(Toggled::True))
}

fn is_off(h: &Shown, label: &str) -> bool {
    choice(h, label).is_some_and(|node| node.accesskit_node().is_disabled())
}

/// Whether the button `label` is there and can be clicked.
fn ready(h: &Shown, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled())
}

/// Takes the choice `label` of the window.
fn pick(h: &mut Shown, label: &str) {
    until(h, label, |h| choice(h, label).is_some());
    // a window finds its place over the first frames: a click goes where the choice stands then
    h.run_steps(3);
    choice(h, label).expect("it is there").click();
    h.run_steps(3);
}

/// Takes `speed` from the list that shows `now`.
fn pick_speed(h: &mut Shown, now: &str, speed: &str) {
    let list = By::new().predicate(|node| node.role() == Role::ComboBox && node.value().as_deref() == Some(now));
    h.get(list).click();
    h.run_steps(3);
    h.get_by_label(speed).click();
    h.run_steps(3);
}

#[test]
fn a_lane_is_drawn_as_the_window_says() {
    let mut bench = Bench::new(|_| {});
    let h = &mut bench.h;
    pick(h, "Video");
    assert!(chosen(h, "30") && chosen(h, "Its own"), "a lane that is a sound is heard");
    assert!(h.query_by_label_contains("folder videos").is_some(), "where the file goes, before the click");
    assert!(h.query_by_label_contains("120 frames of 960 × 480 pixels").is_some(), "4 s at 30 a second");
    pick(h, "60");
    pick(h, "The view follows the playhead");
    pick(h, "Another lane's");
    let (scene, how) = bench.exported();
    let picture = LanePicture {
        track: bench.track,
        span: Some(range(2, 6)),
        width: 480,
        height: 240,
        theme: None,
    };
    assert_eq!(
        scene,
        SceneOwned::Lane { picture, follows: Some(Nanos::new(400_000_000)) },
        "a tenth of the span at once"
    );
    let as_chosen = Rendering {
        rate: Count::new(60),
        speed: Speed::RECORDED,
        scale: Percent::new(200),
        sound: SceneSound::Of(bench.hum),
    };
    assert_eq!(how, as_chosen);
}

#[test]
fn an_xy_view_of_two_lanes_has_no_sound_of_its_own() {
    let mut bench = Bench::new(|request| {
        let of = |track| SeriesChannel { run: RunId { record: [1; 16], nonce: 1 }, track, channel: 0 };
        let Ok(FilmView::Lane(across)) = request.film else {
            panic!("a lane")
        };
        request.film = Ok(FilmView::Xy(TrackPair { x: of(across), y: of(TrackId(across.0 + 1_000)) }));
    });
    let h = &mut bench.h;
    pick(h, "Video");
    assert!(is_off(h, "Its own") && chosen(h, "None"), "neither lane alone is what it shows");
    pick(h, "Another lane's");
    h.get(By::new().predicate(|node| node.role() == Role::ComboBox && node.value().as_deref() == Some("Hall")));
}

#[test]
fn a_speed_turns_the_sound_off_and_the_recordings_brings_it_back() {
    let mut bench = Bench::new(|_| {});
    let h = &mut bench.h;
    pick(h, "Video");
    pick_speed(h, "1×", "1/10×");
    assert!(chosen(h, "None") && is_off(h, "Its own") && is_off(h, "Another lane's"), "no sound at a tenth");
    let why = "A video has a sound only at the speed of the recording";
    assert!(h.query_by_label(why).is_some(), "the reason is written");
    pick_speed(h, "1/10×", "1×");
    assert!(chosen(h, "Its own") && !is_off(h, "Its own"), "what was chosen is back");
    pick_speed(h, "1×", "1/10×");
    let (_, how) = bench.exported();
    assert_eq!((how.speed, how.sound), (Speed { times: 1, over: 10 }, SceneSound::Silent));
}

#[test]
fn a_lane_that_is_no_sound_has_none_of_its_own() {
    let mut bench = Bench::new(|request| {
        for source in &mut request.sources {
            source.is_sound = false;
            source.sounds.clear();
        }
    });
    let h = &mut bench.h;
    pick(h, "Video");
    assert!(chosen(h, "None") && is_off(h, "Its own") && is_off(h, "Another lane's"));
    let (_, how) = bench.exported();
    assert_eq!(how.sound, SceneSound::Silent);
}

#[test]
fn a_table_shows_the_video_off_with_its_reason() {
    let mut bench = Bench::new(|request| {
        request.sources = vec![ExportSource::table("Gains".to_owned(), DataPathOwned(cut_text("gains.csv")))];
        request.film = Err(FilmView::ONLY);
    });
    let h = &mut bench.h;
    h.run_steps(3);
    assert!(is_off(h, "Video"), "a table is no video");
    choice(h, "Video").expect("it is there").hover();
    until(h, "the reason", |h| h.query_by_label_contains(FilmView::ONLY).is_some());
}

#[test]
fn a_film_too_long_cannot_be_started() {
    let mut bench = Bench::new(|request| request.spans.selection = Ok(range(0, 1_000)));
    let h = &mut bench.h;
    pick(h, "Video");
    assert!(ready(h, "Export"), "1000 s as recorded are a video");
    pick_speed(h, "1×", "1/1000×");
    assert!(!ready(h, "Export"), "30 million frames are none");
    assert!(h.query_by_label_contains("at most 8 388 608 frames").is_some(), "the reason is written");
    assert!(bench.drawing.asked().is_none());
}

#[test]
fn a_window_without_a_gpu_makes_no_video_and_says_why() {
    let mut bench = Bench::on(None, |_| {});
    let h = &mut bench.h;
    pick(h, "Video");
    assert!(!ready(h, "Export"));
    assert!(
        h.query_by_label_contains("without the GPU interface a video needs").is_some(),
        "the reason is written"
    );
}

#[test]
fn stop_cancels_the_job() {
    let mut bench = Bench::new(|_| {});
    pick(&mut bench.h, "Video");
    bench.exported();
    let h = &mut bench.h;
    until(h, "the job", |h| ready(h, "Stop") && ready(h, "In the background"));
    h.run_steps(3);
    h.get_by_label("Stop").click();
    let drawing = bench.drawing.clone();
    until(h, "the job stopped", |_| drawing.asked().is_some_and(|(_, _, stopped)| stopped));
}
