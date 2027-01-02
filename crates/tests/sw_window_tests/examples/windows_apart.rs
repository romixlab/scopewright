//! The app with projects in OS windows of their own whose timelines are heavy, for the test that starts it on a headless
//! compositor (PLAT-8, tests/it/apart.rs). Each window asks for a frame after each frame, and a line on stdout tells how
//! many the main one and all of the projects' have drawn: `ms=1200 main=70 project=12 gap=17`, `gap` the longest time in ms
//! between two frames of the main one.
//!
//! `windows_apart FOLDER LANES SLOW WINDOWS`: where the projects go, how many sound lanes each timeline shows, how many
//! ms a tile beside it takes to draw, and how many projects move out; with 0 one stays in the main window.

use std::error::Error;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use futures_lite::future::block_on;
use scopewright::session::Session;
use scopewright::{App, Layered, Sources};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionId, SessionTime};
use sw_api::sw_session_api::{FilePathOwned, JobStateOwned, Jobs as _, Project as _, ProjectPathOwned, Session as _, Tapes as _};
use sw_sound_testkit::Clip;
use ve_app::Side;
use ve_native::{WindowApp, WindowCx, WindowFrame};
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Nanos;

/// The frames the project's window drew.
static PROJECT: AtomicU64 = AtomicU64::new(0);
/// How long the tile takes to draw, in ms.
static SLOW: AtomicU64 = AtomicU64::new(0);
/// Whether the project stays in the main window, whose frames then count as its own.
static STAYS: AtomicBool = AtomicBool::new(false);

/// How often a line is printed.
const EVERY: Duration = Duration::from_millis(100);
/// The frames the main window draws between two steps, with its tiles laid out by then.
const SETTLED: u64 = 30;
/// How long the files may take to be read and saved.
const JOBS_WITHIN: Duration = Duration::from_secs(30);

/// A tile that counts the frames of the window it is in, once that is the project's own.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Counter {}

#[typetag::serde]
impl Widget for Counter {
    fn init(&mut self, _cx: &Context) {}

    fn moved(&mut self, _ctx: &egui::Context) {}

    fn base_title(&self) -> &'static str {
        "Counter"
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        ui.label("Counts the frames");
        if !STAYS.load(Ordering::Relaxed) && ui.ctx().input(|input| input.viewport().title.as_deref() == Some(scopewright::DISPLAY_NAME)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(SLOW.load(Ordering::Relaxed)));
        PROJECT.fetch_add(1, Ordering::Relaxed);
        ui.ctx().request_repaint();
    }
}

/// The app in its main window, which moves the projects out and tells the counts.
struct Told {
    app: App,
    /// The projects still to open.
    benches: Vec<ProjectPathOwned>,
    /// The project that is open and moves out next.
    opened: Option<SessionId>,
    /// The project has its slow tile.
    filled: bool,
    began: Instant,
    frames: u64,
    last_frame: Instant,
    gap: Duration,
    last_line: Instant,
}

impl Told {
    /// Opens the next project, gives it the slow tile or moves it out: one of these each call.
    fn step(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(id) = self.opened else {
            if let Some(bench) = self.benches.pop() {
                let session = self.app.session().clone();
                let opened = block_on(session.served().session().open(&CallContext::local(), bench));
                self.opened = Some(opened.map_err(|e| format!("{e:?}"))?);
            }
            return Ok(());
        };
        if !self.filled {
            self.app.shell_mut().open_widget_beside(Box::new(Counter::default()), Side::Right, 0.2);
            self.filled = true;
        } else if !STAYS.load(Ordering::Relaxed) {
            self.app.move_out(id, None);
            (self.opened, self.filled) = (None, false);
        }
        Ok(())
    }
}

impl WindowApp for Told {
    fn logic(&mut self, ctx: &egui::Context, window: &mut WindowFrame<'_>) {
        self.app.logic(ctx, window);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut WindowFrame<'_>) {
        self.app.ui(ui, window);
        self.frames += 1;
        self.gap = self.gap.max(self.last_frame.elapsed());
        self.last_frame = Instant::now();
        if self.frames.is_multiple_of(SETTLED)
            && let Err(error) = self.step()
        {
            // a measured count without all its windows would mislead
            panic!("the projects do not move out: {error}");
        }
        if self.last_line.elapsed() >= EVERY {
            self.last_line = Instant::now();
            let (ms, gap) = (self.began.elapsed().as_millis(), std::mem::take(&mut self.gap).as_millis());
            let mut out = std::io::stdout();
            let line = writeln!(out, "ms={ms} main={} project={} gap={gap}", self.frames, PROJECT.load(Ordering::Relaxed));
            if line.and_then(|()| out.flush()).is_err() {
                // the test that read it is gone
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ui.ctx().request_repaint();
    }

    fn on_exit(&mut self) {
        self.app.on_exit();
    }
}

/// `path` as the session area takes a project.
fn project(path: &Path) -> Result<ProjectPathOwned, Box<dyn Error>> {
    Ok(ProjectPathOwned(MaxLen::new(path.display().to_string()).map_err(|e| format!("{e:?}"))?))
}

/// Waits until the session's jobs ended: a file is read and a project saved on tasks of their own.
fn settle(session: &Session) -> Result<(), Box<dyn Error>> {
    let began = Instant::now();
    while block_on(session.served().session().jobs().list(&CallContext::local()))
        .map_err(|e| format!("{e:?}"))?
        .iter()
        .any(|job| job.state == JobStateOwned::Running)
    {
        if began.elapsed() > JOBS_WITHIN {
            return Err("the session's jobs do not end".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Saves a project `name` of `lanes` sounds in `folder`, closed again.
fn bench(session: &Session, (folder, name): (&Path, &str), lanes: usize) -> Result<ProjectPathOwned, Box<dyn Error>> {
    let (cx, area) = (CallContext::local(), session.served().session());
    for lane in 0..lanes {
        let file = folder.join(format!("{name}-hum{lane}.wav"));
        let clicks: Vec<usize> = (1..400).map(|n| n * 1_200).collect();
        Clip { rate: 48_000, bytes: 2 }.wav(&file, &sw_sound_testkit::clicks(16, 480_000, &clicks, 96))?;
        let path = FilePathOwned(MaxLen::new(file.display().to_string()).map_err(|e| format!("{e:?}"))?);
        block_on(area.tapes().open_sound(&cx, path, Some(SessionTime::new(Nanos::new(0))), false)).map_err(|e| format!("{e:?}"))?;
    }
    settle(session)?;
    let path = project(&folder.join(format!("{name}.wwt")))?;
    block_on(area.project().save_as(&cx, path.clone())).map_err(|e| format!("{e:?}"))?;
    settle(session)?;
    block_on(area.project().close(&cx)).map_err(|e| format!("{e:?}"))?;
    Ok(path)
}

/// Saves `projects` projects of `lanes` sounds each in `folder` and leaves an empty one open.
fn fill(session: &Session, folder: &Path, (lanes, projects): (usize, usize)) -> Result<Vec<ProjectPathOwned>, Box<dyn Error>> {
    let benches = (0..projects)
        .map(|n| bench(session, (folder, &format!("bench{n}")), lanes))
        .collect::<Result<_, _>>()?;
    let empty = project(&folder.join("empty.wwt"))?;
    block_on(session.served().session().project().save_as(&CallContext::local(), empty)).map_err(|e| format!("{e:?}"))?;
    settle(session)?;
    Ok(benches)
}

/// The app over a filled session, its files in `folder`.
fn start(cx: &WindowCx<'_>, folder: PathBuf, load: (usize, usize)) -> Result<Told, Box<dyn Error>> {
    let tool = || sw_settings::tool("0.0.0");
    let sets = vec![("start.page".to_owned(), "plain".to_owned())];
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
    let benches = fill(&session, &folder, load)?;
    let options = || scopewright::options(scopewright::build_info()).persist(false);
    let now = Instant::now();
    Ok(Told {
        app: App::with_session(cx, None, options, (session, calls), layered),
        benches,
        opened: None,
        filled: false,
        began: now,
        frames: 0,
        last_frame: now,
        gap: Duration::ZERO,
        last_line: now,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mut next = |what: &'static str| args.next().ok_or(what);
    let folder = PathBuf::from(next("give a folder")?);
    let lanes = next("give a number of lanes")?.parse()?;
    SLOW.store(next("give the ms a tile takes")?.parse()?, Ordering::Relaxed);
    let windows: usize = next("give a number of windows")?.parse()?;
    STAYS.store(windows == 0, Ordering::Relaxed);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(scopewright::DISPLAY_NAME)
            .with_inner_size([1100.0, 700.0]),
        renderer: eframe::Renderer::Wgpu,
        persistence_path: Some(folder.join("app.ron")),
        ..ve_native::native_options()
    };
    ve_native::run_windows("windows_apart", options, move |cx| {
        let told = start(cx, folder, (lanes, windows.max(1))).map_err(|error| error.to_string())?;
        Ok(Box::new(told))
    })?;
    Ok(())
}
