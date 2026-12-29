//! The app with an XY view of two tracks beside the timeline or in an OS window of its own, for measuring how often each
//! window draws by itself (TL-150, vhrd_egui PLT-25). Nothing here asks for a frame once the tiles stand.
//!
//! A line on stdout each 100 ms tells how many frames the main window drew so far, how often its logic ran, drawn or not,
//! how many times the tile was drawn, the longest time in ms between two of those since the last line, and how many
//! inputs are still to come: `ms=1200 main=70 logic=71 tile=12 gap=17 inputs=0`.
//!
//! `tiles_apart FOLDER WHAT PLACE`: WHAT is `rest`, `play` (the timeline plays a sound), `record` (a run is written while
//! it shows), `values` (a table of a live value of the demo's dongle, two channels of its converter recorded) or `demo` (the
//! demo loop's XY view, its clock ahead until the scene that draws in it); PLACE is `main` or `apart`. `tests/it/apart.rs`
//! runs it in a headless compositor.

use std::error::Error;
use std::f32::consts::TAU;
use std::io::Write as _;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui;
use futures_lite::future::block_on;
use scopewright::session::Session;
use scopewright::{App, Layered, Sources};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SeriesChannel, SessionTime, TrackPair, TrackRef};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::{FilePathOwned, Session as _, Sources as _, Tapes as _};
use sw_capture::eventfull_store::SeriesWriter;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Capture, SeriesTrack, Tick, TrackHints};
use sw_demo_dongle::DemoPortwright;
use sw_devices::DemoMaker as _;
use sw_settings::SessionSettings;
use sw_sound_testkit::Clip;
use sw_timeline_ui::{DemoXyWidget, EventTableWidget, XyWidget};
use ve_app::Side;
use ve_native::{WindowApp, WindowCx, WindowFrame};
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::{Magnitude, Millis, Nanos};
use ww_tape::Element;

const RATE: u32 = 48_000;
/// How long the sound may take to be read.
const READ_WITHIN: Duration = Duration::from_secs(20);
/// How long the app may settle before each step.
const STEP: Duration = Duration::from_millis(700);

/// How far the demo loop's clock moves ahead in a frame, in seconds, before the scene with an XY pair: the loop takes
/// steps of 100 ms at most.
const AHEAD: f64 = 0.08;

/// How often a channel of the dongle's converter is read: several times in a frame.
const READ_EVERY: Millis<u32> = Millis::new(5);
/// How the names of its channels begin.
const CHANNELS: &str = "adc.";

/// How often a line is printed.
const EVERY: Duration = Duration::from_millis(100);

/// The frames the main window drew.
static MAIN: AtomicU64 = AtomicU64::new(0);
/// The times its logic ran, drawn or hidden.
static LOGIC: AtomicU64 = AtomicU64::new(0);
/// The inputs still to come.
static INPUTS: AtomicUsize = AtomicUsize::new(0);
/// The times the tile was drawn.
static TILE: AtomicU64 = AtomicU64::new(0);
/// Whether the demo loop shows the scene that draws in its XY view.
static DRAWS: AtomicBool = AtomicBool::new(false);
/// When it was drawn last, and the longest time between two frames since the last line.
static GAP: Mutex<(Option<Instant>, Duration)> = Mutex::new((None, Duration::ZERO));

/// A tile that counts how often it is drawn.
#[derive(serde::Serialize, serde::Deserialize)]
struct Watched {
    tile: Box<dyn Widget>,
}

#[typetag::serde]
impl Widget for Watched {
    fn init(&mut self, cx: &Context) {
        self.tile.init(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.tile.moved(ctx);
    }

    fn logic(&mut self, cx: &Context) {
        self.tile.logic(cx);
    }

    fn base_title(&self) -> &'static str {
        self.tile.base_title()
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &Context, id: egui::Id) {
        TILE.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        let mut gap = GAP.lock().unwrap_or_else(PoisonError::into_inner);
        gap.1 = gap.1.max(gap.0.replace(now).map_or(Duration::ZERO, |last| now - last));
        drop(gap);
        self.tile.ui(ui, cx, id);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Rest,
    Play,
    Record,
    Values,
    Demo,
}

/// What the tile shows.
#[derive(Clone, Copy)]
enum Shows {
    Pair(TrackPair),
    Table(TrackRef),
    /// The demo loop's pair.
    Demo,
}

/// Sample `n` of a slowly turning figure: across and up.
fn figure(n: u32) -> [f32; 2] {
    let angle = TAU * n as f32 / RATE as f32;
    [(3.0 * angle).cos(), (2.03 * angle).sin()]
}

/// Two tracks of a run being written.
struct Pair {
    /// Writes the run while it lives.
    _capture: Capture,
    x: SeriesWriter,
    y: SeriesWriter,
    pair: TrackPair,
}

fn add(capture: &mut Capture, label: &str) -> Result<(sw_api::sw_api_types::TrackId, SeriesWriter), Box<dyn Error>> {
    let shape = SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::F32,
        rate: NonZeroU32::new(RATE).ok_or("a rate")?,
        scale: Magnitude::ONE,
    };
    Ok(capture.add_series(&shape, Tick(0), TrackHints::default())?)
}

impl Pair {
    fn begin(session: &Session) -> Result<Self, Box<dyn Error>> {
        let mut capture = session.commands().captures().begin(1)?;
        let ((xt, x), (yt, y)) = (add(&mut capture, "across")?, add(&mut capture, "up")?);
        let channel = |track| SeriesChannel { run: capture.id(), track, channel: 0 };
        let pair = TrackPair { x: channel(xt), y: channel(yt) };
        Ok(Self { _capture: capture, x, y, pair })
    }

    /// Writes `range` of the figure's samples.
    fn write(&mut self, range: std::ops::Range<u32>) -> Result<(), Box<dyn Error>> {
        let (x, y): (Vec<f32>, Vec<f32>) = range.map(|n| figure(n).into()).unzip();
        self.x.push_samples(&x)?;
        self.y.push_samples(&y)?;
        Ok(())
    }
}

/// Writes a run at the pace of its clock, from a thread, until the app ends.
fn record(session: &Session) -> Result<TrackPair, Box<dyn Error>> {
    let mut run = Pair::begin(session)?;
    let pair = run.pair;
    run.write(0..RATE)?;
    std::thread::spawn(move || {
        let (began, mut at) = (Instant::now(), RATE);
        loop {
            std::thread::sleep(Duration::from_millis(2));
            let to = RATE + (began.elapsed().as_secs_f64() * f64::from(RATE)) as u32;
            if let Err(error) = run.write(at..to) {
                eprintln!("the run ends: {error}");
                return;
            }
            at = to;
        }
    });
    Ok(pair)
}

/// Records two channels of the converter of the demo's dongle, whose time a thread moves on until the app ends; the
/// track of the first.
fn values(session: &Session) -> Result<TrackRef, Box<dyn Error>> {
    let commands = session.commands();
    commands.use_session_settings(SessionSettings { adc_read_every: READ_EVERY, ..SessionSettings::default() });
    let dongle = block_on(DemoPortwright.start()).map_err(|e| format!("{e:?}"))?;
    let role = RoleOwned(MaxLen::new("demo0".to_owned()).map_err(|e| format!("{e:?}"))?);
    commands.mount("demo0", dongle.api()).map_err(|e| format!("{e:?}"))?;
    std::thread::spawn(move || {
        loop {
            let began = Instant::now();
            std::thread::sleep(Duration::from_millis(2));
            let by = u32::try_from(began.elapsed().as_millis()).unwrap_or(u32::MAX);
            if let Err(error) = block_on(dongle.advance(Millis::new(by))) {
                eprintln!("the dongle ends: {error:?}");
                return;
            }
        }
    });
    let (served, cx) = (session.served(), CallContext::local());
    let listed = block_on(served.session().sources().list(&cx)).map_err(|e| format!("{e:?}"))?;
    let of_converter = listed.iter().map(|source| &source.source);
    let of_converter = of_converter.filter(|source| source.role == role && source.path.as_str().starts_with(CHANNELS));
    let pair: Vec<_> = of_converter.take(2).cloned().collect();
    if pair.len() < 2 {
        return Err("the dongle has no two channels".into());
    }
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(pair).map_err(|e| format!("{e:?}"))?),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = block_on(served.capture().record(&cx, spec)).map_err(|e| format!("{e:?}"))?;
    let described = commands.captures().store().described(tape.run)?;
    let track = described.tracks.values().next().map(track_def_id).ok_or("no track")?;
    Ok(TrackRef { run: tape.run, track })
}

/// Opens a sound of two channels, a minute long, from a file in `folder`.
fn clip(session: &Session, folder: &Path) -> Result<TrackPair, Box<dyn Error>> {
    let level = |turns: f32| (turns * 26_000.0) as i64;
    let samples: Vec<i64> = (0..RATE * 60).flat_map(|n| figure(n).map(level)).collect();
    let file = folder.join("figure.wav");
    Clip { rate: RATE, bytes: 2 }.wav_channels(&file, 2, &samples)?;
    let path = FilePathOwned(MaxLen::new(file.display().to_string()).map_err(|e| format!("{e:?}"))?);
    let served = session.served();
    let api = served.session();
    let tapes = api.tapes();
    block_on(tapes.open_sound(&CallContext::local(), path, Some(SessionTime::new(Nanos::new(0))), false)).map_err(|e| format!("{e:?}"))?;
    let began = Instant::now();
    loop {
        // the sound is read on a thread of its own
        let captures = session.commands().captures();
        if let Some(run) = captures.store().snapshot()?.closed.first().copied()
            && let Some(track) = captures
                .store()
                .described(run)?
                .tracks
                .values()
                .find(|def| sw_sound::is_sound(def))
                .map(track_def_id)
        {
            let channel = |channel| SeriesChannel { run, track, channel };
            return Ok(TrackPair { x: channel(0), y: channel(1) });
        }
        if began.elapsed() > READ_WITHIN {
            return Err("the sound is not read".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Told {
    app: App,
    is_apart: bool,
    shows: Shows,
    /// How far the main window's clock is ahead, in seconds.
    ahead: f64,
    step: u32,
    /// The input still to come: a click in the timeline and Shift+Space, which plays to the end of the run.
    input: Vec<egui::Event>,
    next: Instant,
}

impl Told {
    /// Moves the tile to an OS window of its own; whether there was one.
    fn send_away(&mut self) -> Result<bool, Box<dyn Error>> {
        let mut arrangement = self.app.shell().arrangement()?;
        let owners = arrangement.pointer_mut("/desks").and_then(|d| d.as_object_mut());
        let mut moved = false;
        let pages = owners.into_iter().flat_map(|owners| owners.values_mut()).filter_map(|pages| pages.as_object_mut());
        for desk in pages.flat_map(|pages| pages.values_mut()) {
            let Some(slots) = desk.pointer_mut("/widgets/slots").and_then(|s| s.as_array_mut()) else {
                continue;
            };
            for slot in slots {
                if slot.to_string().contains("Watched")
                    && let Some(viewport) = slot.pointer_mut("/frame/placement/viewport")
                {
                    *viewport = 1.into();
                    moved = true;
                }
            }
        }
        if moved {
            self.app.shell_mut().arrange(arrangement)?;
        }
        Ok(moved)
    }

    fn step(&mut self) -> Result<(), Box<dyn Error>> {
        let is_there = match self.step {
            0 => {
                let tile: Box<dyn Widget> = match self.shows {
                    Shows::Pair(pair) => Box::new(XyWidget::on(pair)),
                    Shows::Table(track) => Box::new(EventTableWidget::on(track)),
                    Shows::Demo => Box::<DemoXyWidget>::default(),
                };
                self.app.shell_mut().open_widget_beside(Box::new(Watched { tile }), Side::Right, 0.4);
                true
            }
            1 => !self.is_apart || self.send_away()?,
            _ => return Ok(()),
        };
        self.step += u32::from(is_there);
        if self.step == 2 {
            std::thread::spawn(tell);
        }
        Ok(())
    }
}

/// A click in the lanes and Shift+Space, an event for each frame, the last first.
fn played() -> Vec<egui::Event> {
    let (pos, modifiers) = (egui::pos2(300.0, 400.0), egui::Modifiers::NONE);
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };
    let (key, shift) = (egui::Key::Space, egui::Modifiers::SHIFT);
    let space = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: shift,
    };
    let gone = egui::Event::PointerGone;
    vec![
        space(false),
        space(true),
        gone,
        button(false),
        button(true),
        egui::Event::PointerMoved(pos),
    ]
}

impl WindowApp for Told {
    fn raw_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // a headless compositor has no keyboard to give the focus
        input.focused = true;
        if let Some(viewport) = input.viewports.get_mut(&input.viewport_id) {
            viewport.focused = Some(true);
        }
        if self.step == 2
            && let Some(event) = self.input.pop()
        {
            input.events.push(event);
            INPUTS.store(self.input.len(), Ordering::Relaxed);
            ctx.request_repaint();
        }
        if matches!(self.shows, Shows::Demo) {
            if self.step == 2 && !DRAWS.load(Ordering::Relaxed) {
                self.ahead += AHEAD;
            }
            input.time = input.time.map(|time| time + self.ahead);
        }
        self.app.raw_input(ctx, input);
    }

    fn logic(&mut self, ctx: &egui::Context, window: &mut WindowFrame<'_>) {
        LOGIC.fetch_add(1, Ordering::Relaxed);
        self.app.logic(ctx, window);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut WindowFrame<'_>) {
        self.app.ui(ui, window);
        MAIN.fetch_add(1, Ordering::Relaxed);
        let scene = sw_timeline_ui::demo_xy_scene(ui.ctx(), self.app.session().commands().focused());
        DRAWS.store(scene.is_some(), Ordering::Relaxed);
        if self.step < 2 {
            if self.next.elapsed() >= STEP {
                self.next = Instant::now();
                if let Err(error) = self.step() {
                    // a measure without its tiles would mislead
                    panic!("the tiles do not stand: {error}");
                }
            }
            ui.ctx().request_repaint();
        }
    }

    fn on_exit(&mut self) {
        self.app.on_exit();
    }
}

fn start(cx: &WindowCx<'_>, folder: PathBuf, (what, is_apart): (What, bool)) -> Result<Told, Box<dyn Error>> {
    let tool = || sw_settings::tool("0.0.0");
    let sets = vec![("start.page".to_owned(), if what == What::Demo { "shipped" } else { "plain" }.to_owned())];
    let layered = Layered::load(tool(), Sources::new(&tool(), vc_settings::Files::default(), |_| None, sets));
    let settings = layered.settings().session;
    let calls = scopewright::session::promise_settings(&layered.settings().calls);
    let limits = sw_commands::Limits::default();
    let (session, calls, problem) = Session::for_this_user(Some(folder.clone()), limits, settings.threads, calls)?;
    // no worker lies beside an example
    session.commands().use_importer(sw_data::import::Importer::in_place());
    if let Some(problem) = problem {
        return Err(problem.into());
    }
    let shows = match what {
        What::Record => Shows::Pair(record(&session)?),
        What::Rest | What::Play => Shows::Pair(clip(&session, &folder)?),
        What::Values => Shows::Table(values(&session)?),
        What::Demo => Shows::Demo,
    };
    let options = || scopewright::options(scopewright::build_info()).persist(false);
    let input = if what == What::Play { played() } else { Vec::new() };
    INPUTS.store(input.len(), Ordering::Relaxed);
    Ok(Told {
        app: App::with_session(cx, None, options, (session, calls), layered),
        is_apart,
        shows,
        ahead: 0.0,
        step: 0,
        input,
        next: Instant::now(),
    })
}

/// Prints a line each [EVERY], once the tiles stand; from a thread, so that windows at rest are told of too.
fn tell() {
    let began = Instant::now();
    loop {
        std::thread::sleep(EVERY);
        let gap = std::mem::take(&mut GAP.lock().unwrap_or_else(PoisonError::into_inner).1);
        let (main, tile) = (MAIN.load(Ordering::Relaxed), TILE.load(Ordering::Relaxed));
        let (logic, inputs) = (LOGIC.load(Ordering::Relaxed), INPUTS.load(Ordering::Relaxed));
        let (ms, gap) = (began.elapsed().as_millis(), gap.as_millis());
        // the test that reads the lines may have ended
        if writeln!(std::io::stdout(), "ms={ms} main={main} logic={logic} tile={tile} gap={gap} inputs={inputs}").is_err() {
            return;
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mut next = |what: &'static str| args.next().ok_or(what);
    let folder = PathBuf::from(next("give a folder")?);
    let what = match next("give rest, play, record, values or demo")?.as_str() {
        "rest" => What::Rest,
        "play" => What::Play,
        "record" => What::Record,
        "values" => What::Values,
        "demo" => What::Demo,
        other => return Err(format!("no such case: {other}").into()),
    };
    let is_apart = next("give main or apart")? == "apart";
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(scopewright::DISPLAY_NAME)
            .with_inner_size([1100.0, 700.0]),
        renderer: eframe::Renderer::Wgpu,
        persistence_path: Some(folder.join("app.ron")),
        ..ve_native::native_options()
    };
    ve_native::run_windows("tiles_apart", options, move |cx| {
        let told = start(cx, folder, (what, is_apart)).map_err(|error| error.to_string())?;
        Ok(Box::new(told))
    })?;
    Ok(())
}
