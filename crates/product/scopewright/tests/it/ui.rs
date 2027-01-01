//! Headless UI tests through `egui_kittest`: the real `App` in its shell, widgets found through `AccessKit`, wgpu
//! image snapshots.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable};
use ve_basics::perf::{ManualClock, Recorder, RingRecorder, Settings};

use im_promise::{Runtime, Settings as PromiseSettings, Wake};
use scopewright::session::Session;
use scopewright::{App, DISPLAY_NAME, Layered, Sources};
use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;
use std::sync::Arc;
use sw_commands::SettledTasks;
use ve_native::{WindowApp, WindowCx, WindowFrame};

use crate::settled::TestSession;

/// A build that never changes, so the snapshot does not move with the commit or the clock.
pub const BUILD: ve_basics::BuildInfo = ve_basics::BuildInfo {
    name: "scopewright",
    version: "0.0.0",
    git_sha: "0000000",
    build_time: "unknown",
    debug: false,
    commit_unix: None,
};

/// The app's options made the same on every machine and run: a fixed build, the brand colours whatever the
/// desktop theme, no window controls, nothing saved, the frame readout on a clock that does not move.
pub fn fixed() -> ve_app::ShellOptions {
    let mut options = scopewright::options(BUILD);
    options.shell.desktop_theme = None;
    // Neither the desktop's Hyprland nor the machine's memory pressure decides a test.
    options.shell.resume.hyprland = false;
    options.shell.resume.pressure = None;
    // Nor the process's faults and swap, nor a prefetch of its memory.
    options.shell.resume_guard = Some(
        ve_app::ve_shell::ResumeGuard::new(options.shell.resume)
            .with_probe(Box::new(ve_os::resume::FakeProbe::new()))
            .with_prefetcher(ve_os::resume::Prefetcher::fake().0),
    );
    let rec = RingRecorder::with_clock(Settings::default(), ManualClock::new()).expect("valid settings");
    options.persist(false).desktop(ve_theme::topbar::Desktop::Tiling).recorder(Recorder::new(rec))
}

/// eframe's storage in memory, for a test that restarts the app on what it saved.
#[derive(Default)]
pub struct MemStorage(pub std::collections::HashMap<String, String>);

impl eframe::Storage for MemStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

/// The app in the window the test holds: what `ve_native` runs where one thread draws every window.
struct Shared(Rc<RefCell<App>>);

impl WindowApp for Shared {
    fn logic(&mut self, ctx: &egui::Context, window: &mut WindowFrame<'_>) {
        self.0.borrow_mut().logic(ctx, window);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut WindowFrame<'_>) {
        self.0.borrow_mut().ui(ui, window);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.0.borrow_mut().save(storage);
    }

    fn on_exit(&mut self) {
        self.0.borrow_mut().on_exit();
    }

    fn persist_egui_memory(&self) -> bool {
        self.0.borrow().persist_egui_memory()
    }

    fn raw_input(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.0.borrow_mut().raw_input(ctx, raw_input);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.0.borrow().clear_color(visuals)
    }
}

/// The app with its panels' calls on a runtime the test settles by hand: before each frame and after it, and its
/// session's background work waited for after it, so a call a frame starts has answered by the next one, the same on
/// every machine and run. Its project windows draw in the same frame, after the main one.
pub struct Settled {
    /// None once they exited: `ve_native` ends the app as eframe drops it.
    windows: Option<Box<dyn eframe::App>>,
    app: Rc<RefCell<App>>,
    calls: sw_ui_testkit::Calls,
    tasks: Arc<SettledTasks>,
}

impl Settled {
    /// The app `make` builds in the window of `cc` over `session`, on the calls runtime it is given.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        session: &TestSession,
        make: impl FnOnce(&WindowCx<'_>, (Session, Runtime)) -> App + 'static,
    ) -> Self {
        let (runtime, calls) = Runtime::manual(Wake::None, PromiseSettings::default());
        let made: Rc<RefCell<Option<Rc<RefCell<App>>>>> = Rc::default();
        let (kept, over) = (Rc::clone(&made), Session::clone(session));
        let start = ve_native::app_creator(move |cx| {
            let app = Rc::new(RefCell::new(make(cx, (over, runtime))));
            *kept.borrow_mut() = Some(Rc::clone(&app));
            Ok(Box::new(Shared(app)))
        });
        let windows = start(cc).expect("the app starts");
        let app = made.borrow_mut().take().expect("made with its window");
        Self {
            windows: Some(windows),
            app,
            calls: sw_ui_testkit::Calls::new(calls),
            tasks: Arc::clone(session.tasks()),
        }
    }

    /// The app, as it is between two frames.
    pub fn app(&self) -> Ref<'_, App> {
        self.app.borrow()
    }

    /// The app, to change it between two frames.
    pub fn app_mut(&self) -> RefMut<'_, App> {
        self.app.borrow_mut()
    }
}

impl eframe::App for Settled {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.calls.frame(ctx);
        if let Some(windows) = &mut self.windows {
            windows.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(windows) = &mut self.windows {
            windows.ui(ui, frame);
        }
        self.calls.settle_with(&self.tasks);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(windows) = &mut self.windows {
            windows.save(storage);
        }
    }

    fn on_exit(&mut self) {
        self.windows = None;
    }

    fn persist_egui_memory(&self) -> bool {
        self.windows.as_ref().is_none_or(|windows| windows.persist_egui_memory())
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(windows) = &mut self.windows {
            windows.raw_input_hook(ctx, raw_input);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.windows.as_ref().map_or([0.0; 4], |windows| windows.clear_color(visuals))
    }
}

/// The flag every app test sets: the start page's demo loop off, which moves on each frame and puts the start card
/// under its lane.
pub const NO_DEMO: (&str, &str) = ("start.page", "plain");

/// The settings of an app test: the defaults with the flags `sets`, the demo loop off.
pub fn layered(sets: &[(&str, &str)]) -> Layered {
    layered_in(vc_settings::Files::default(), sets)
}

/// [layered] with a user's file at `file`, which keeps what the person switches.
pub fn layered_at(file: std::path::PathBuf) -> Layered {
    layered_in(vc_settings::Files { user: Some(file), ..vc_settings::Files::default() }, &[])
}

fn layered_in(files: vc_settings::Files, sets: &[(&str, &str)]) -> Layered {
    let sets = sets.iter().chain([&NO_DEMO]).map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    let sources = Sources::new(&sw_settings::tool("0.0.0"), files, |_| None, sets);
    Layered::load(sw_settings::tool("0.0.0"), sources)
}

/// The settings of a first start: the defaults, the demo loop on.
pub fn defaults() -> Layered {
    let sources = Sources::new(&sw_settings::tool("0.0.0"), vc_settings::Files::default(), |_| None, Default::default());
    Layered::load(sw_settings::tool("0.0.0"), sources)
}

/// The app with its layout saved: restored from `storage` where given, else as on a first start.
pub fn app_saved(storage: Option<&'static MemStorage>) -> Harness<'static, Settled> {
    app_saved_with(storage, layered(&[]))
}

/// [app_saved] with the settings `layered`.
pub fn app_saved_with(storage: Option<&'static MemStorage>, layered: Layered) -> Harness<'static, Settled> {
    let mut h = Harness::builder().with_size(vec2(1100.0, 700.0)).build_eframe(move |cc| {
        if let Some(s) = storage {
            cc.storage = Some(s);
        }
        let session = TestSession::new("roman", [1; 16]);
        Settled::new(cc, &session, |cx, with| App::with_session(cx, None, || fixed().persist(true), with, layered))
    });
    h.run_steps(4);
    h
}

/// The app at a fixed window size, settled.
pub fn app() -> Harness<'static, Settled> {
    app_on(TestSession::new("roman", [1; 16]))
}

/// [app] on a session clock that never moves, for a snapshot that shows the ruler: on the host's clock its ticks shift
/// with the time the test took.
pub fn held_app() -> Harness<'static, Settled> {
    app_on(TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock)))
}

/// [app] over `session`, such as one an agent joined.
pub fn app_on(session: TestSession) -> Harness<'static, Settled> {
    app_started(session, layered(&[]))
}

/// [app] with the Timeline page laid out as `layout`, as on a first start.
pub fn app_laid(layout: fn() -> ve_app::Layout) -> Harness<'static, Settled> {
    app_laid_on(TestSession::new("roman", [1; 16]), layout)
}

/// [app_laid] over `session`.
pub fn app_laid_on(session: TestSession, layout: fn() -> ve_app::Layout) -> Harness<'static, Settled> {
    let mut h = Harness::builder().with_size(vec2(1100.0, 700.0)).build_eframe(move |cc| {
        let layered = layered(&[]);
        let options = move || fixed().page_layout(scopewright::pages::Page::Timeline.key(), layout);
        Settled::new(cc, &session, move |cx, with| App::with_session(cx, None, options, with, layered))
    });
    h.run_steps(4);
    h
}

/// [app_on] with its layout saved: restored from `storage` where given.
pub fn app_resumed(session: TestSession, storage: Option<&'static MemStorage>) -> Harness<'static, Settled> {
    let mut h = Harness::builder().with_size(vec2(1100.0, 700.0)).build_eframe(move |cc| {
        if let Some(storage) = storage {
            cc.storage = Some(storage);
        }
        let options = || fixed().persist(true);
        Settled::new(cc, &session, move |cx, with| App::with_session(cx, None, options, with, layered(&[])))
    });
    h.run_steps(4);
    h
}

/// [app_on], drawn on a CPU rasteriser the app reaches: for what it draws off screen.
pub fn app_drawn(session: TestSession) -> Harness<'static, Settled> {
    let (builder, _state) = eventfull_headless::gpu_harness();
    let mut h = builder
        .with_size(vec2(1100.0, 700.0))
        .build_eframe(|cc| Settled::new(cc, &session, |cx, with| App::with_session(cx, None, fixed, with, layered(&[]))));
    h.run_steps(4);
    h
}

/// [app_on] with the settings `layered`, such as ones from a scratch file.
pub fn app_started(session: TestSession, layered: Layered) -> Harness<'static, Settled> {
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 700.0))
        .build_eframe(|cc| Settled::new(cc, &session, |cx, with| App::with_session(cx, None, fixed, with, layered)));
    h.run_steps(4);
    h
}

#[test]
fn the_start_page_plays_the_demo_loop_by_default() {
    let mut h = app_started(TestSession::new("roman", [1; 16]), defaults());
    h.run_steps(4);
    // The label of the scene's track (sw_demo's GPIO_LABEL).
    assert!(h.query_by_label("GPIO port").is_some(), "the scene's lane shows above the start card");
}

/// The app starts on the Timeline page while the demo loop is on, so the loop plays whichever page was left.
#[test]
fn a_start_plays_the_demo_loop_whichever_page_was_left() {
    let mut h = app_saved_with(None, defaults());
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.run_steps(4);
    let mut storage = MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static MemStorage = Box::leak(Box::new(storage));
    let mut h = app_saved_with(Some(storage), defaults());
    h.run_steps(4);
    assert!(h.query_by_label("GPIO port").is_some(), "the loop plays on the Timeline page");
}

#[test]
fn shows_name_and_build_info() {
    let mut h = app();
    h.get_by_label(DISPLAY_NAME);
    // the version badge opens the app menu: name, build, reset storage to defaults
    h.get_by_label(ve_basics::BADGE_HOVER).click();
    h.run_steps(2);
    h.get_by_label(BUILD.version);
    h.get_by_label("Reset storage to defaults…");
}

/// The right panel is the inspector, empty with nothing selected.
#[test]
fn the_inspector_says_nothing_is_selected() {
    let mut h = app();
    open_inspector(&mut h);
    h.get_by_label(sw_inspector_ui::INSPECTOR_TITLE);
    h.get_by_label("Nothing selected");
}

/// Every widget reaches the window's session: the shared context holds its commands, with the same actors.
#[test]
fn the_widgets_context_holds_the_sessions_commands() {
    let h = app();
    let app = h.state().app();
    let commands = sw_panels::commands(app.shell().context()).expect("the session's commands");
    let session = app.session().commands();
    assert!(std::sync::Arc::ptr_eq(commands.actors(), session.actors()), "the one session, not a copy");
}

/// Shows the right panel, hidden in a fresh layout, by its toggle at the top bar's end.
pub fn open_inspector(h: &mut Harness<'_, Settled>) {
    rail_button(h, "Right panel").click();
    h.run_steps(4);
    assert_eq!(
        h.state().app().shell().chrome().right_panel_state().shown,
        ve_theme::panel::Shown::Open,
        "one click opens it"
    );
}

/// The left panel's rail icon labelled `label`, not the panel's header that repeats the picked tab's name.
pub fn rail_button<'h>(h: &'h Harness<'_, Settled>, label: &'h str) -> egui_kittest::Node<'h> {
    use egui_kittest::kittest::NodeT;
    h.query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
        .unwrap_or_else(|| panic!("no rail icon {label}"))
}

/// The bottom bar's record button, whether something records or not.
pub fn record_button<'h>(h: &'h Harness<'_, Settled>) -> egui_kittest::Node<'h> {
    let button = h.query_by_label(sw_timeline_ui::RECORD);
    button.or_else(|| h.query_by_label(sw_timeline_ui::RECORDING)).expect("the record button")
}

/// The checkbox of the first switch on the settings page shown.
pub fn setting_switch<'h>(h: &'h Harness<'_, Settled>) -> egui_kittest::Node<'h> {
    setting_switches(h).next().expect("a setting's checkbox")
}

/// The checkboxes of the settings page shown; the bottom bar's loop key is a checkbox too.
pub fn setting_switches<'h>(h: &'h Harness<'_, Settled>) -> impl Iterator<Item = egui_kittest::Node<'h>> {
    use egui_kittest::kittest::NodeT;
    h.query_all_by_role(egui::accesskit::Role::CheckBox)
        .filter(|n| n.accesskit_node().label().as_deref() != Some("Loop the selection"))
}
