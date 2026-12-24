//! The 3D mouse (TL-247). vhrd_egui's ve_spacemouse reads spacenavd's socket on a thread of its own; each frame the
//! app hands the timelines what the puck asks ([sw_timeline_ui::give_puck]): along time it pans, across it scrolls the
//! lanes, a push or pull zooms. The axes, signs, dead zone and speeds are the settings every ve_spacemouse app shares
//! (`spacemouse.toml`), on the Settings window's 3D mouse page. Without spacenavd or the device nothing moves, and the
//! page says why.
//!
//! The app holds one [Puck] in the egui context ([Shared]), so the frame loop and the Settings window of every window
//! reach the same device.

#[cfg(unix)]
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use ve_theme::Tip;
use ve_theme::settings::SettingsUi;

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = ("spacemouse", "3D mouse", "How a 3D mouse (SpaceMouse) moves the timeline, through spacenavd");
/// The words that find the page's panel in the Settings window's search.
const KEYWORDS: [&str; 7] = ["3D mouse", "SpaceMouse", "puck", "spacenavd", "speed", "axis", "calibrate"];
/// Why a build without a Unix socket has no 3D mouse.
#[cfg(not(unix))]
const NO_SPACENAVD: &str = "A 3D mouse works through spacenavd's socket, on Linux and macOS: this build has none.";

/// The device and its settings, one per app.
#[cfg(unix)]
pub(crate) struct Puck {
    mouse: ve_spacemouse::SpaceMouse,
    panel: ve_spacemouse::SettingsPanel,
}

/// The app's [Puck], kept in the egui context.
#[cfg(unix)]
pub(crate) type Shared = Arc<Mutex<Puck>>;

#[cfg(unix)]
fn key() -> egui::Id {
    egui::Id::new("scopewright::puck")
}

#[cfg(unix)]
impl Puck {
    /// Connects to spacenavd on `socket` in the background, its settings from the shared files, and keeps it in `ctx`.
    pub(crate) fn start(ctx: &egui::Context, socket: std::path::PathBuf, config: ve_spacemouse::Config) -> Shared {
        let options = ve_spacemouse::Options { socket, ..Default::default() };
        let puck = Self {
            mouse: ve_spacemouse::SpaceMouse::start(options).with_repaint(ctx),
            panel: ve_spacemouse::SettingsPanel::new(config, ve_spacemouse::CalibrateSteps::TwoD),
        };
        let shared = Arc::new(Mutex::new(puck));
        ctx.data_mut(|data| data.insert_temp(key(), Arc::clone(&shared)));
        shared
    }

    /// Connects to the system's spacenavd, with the settings of the user's and the project's `spacemouse.toml`.
    pub(crate) fn start_default(ctx: &egui::Context) -> Shared {
        Self::start(ctx, ve_spacemouse::DEFAULT_SOCKET.into(), ve_spacemouse::Config::load())
    }

    /// Reads the puck for this frame and gives the timelines what it asks while the app has the focus; draws the
    /// calibrate step's window while it runs.
    fn frame(&mut self, ctx: &egui::Context) {
        sw_timeline_ui::forget_puck(ctx);
        let events = self.mouse.poll();
        self.panel.feed(&events, ctx.input(|i| i.time));
        self.panel.calibration_window(ctx);
        self.panel.leave_guard(ctx);
        // a project's own window may have it
        let focused = ctx
            .input(|i| i.raw.viewports.values().filter_map(|v| v.focused).reduce(|a, b| a || b))
            .unwrap_or(true);
        if self.panel.calibrating() || !focused {
            return;
        }
        let nav = self.panel.mapping().apply(&self.mouse.axes());
        if nav.is_zero() {
            return;
        }
        sw_timeline_ui::give_puck(ctx, sw_timeline_ui::Puck { pan_px_per_s: nav.pan_screen(), zoom_per_s: nav.zoom });
        // the puck held still sends nothing: the view moves on while it is pushed
        ctx.request_repaint();
    }

    /// The page's body: the link to spacenavd, then the shared panel with the puck's motion live.
    fn ui(&mut self, ui: &mut egui::Ui) {
        let status = self.mouse.status();
        let about = format!("The socket {}; the client tries again every 2 s", self.mouse.socket().display());
        Tip::new("spacenavd").text(about).show(ui.label(format!("spacenavd: {}", status.line())));
        let axes = self.mouse.axes();
        self.panel.ui(ui, Some(&axes));
    }
}

/// Does the frame's work of the app's puck kept in `ctx`, if there is one.
pub(crate) fn frame(ctx: &egui::Context) {
    #[cfg(unix)]
    if let Some(shared) = ctx.data(|data| data.get_temp::<Shared>(key()))
        && let Ok(mut puck) = shared.lock()
    {
        puck.frame(ctx);
    }
    #[cfg(not(unix))]
    let _ = ctx;
}

/// Declares the 3D mouse page on the Settings window.
pub(crate) fn declare(s: &mut SettingsUi<'_>) {
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        s.custom("spacemouse.panel", &KEYWORDS, |ui| {
            #[cfg(unix)]
            match ui.ctx().data(|data| data.get_temp::<Shared>(key())).as_deref().map(Mutex::lock) {
                Some(Ok(mut puck)) => puck.ui(ui),
                Some(Err(_)) => {
                    ui.label("The 3D mouse stopped: its state broke in an earlier frame.");
                }
                None => {
                    ui.label("No 3D mouse in this run: the app started without its client.");
                }
            }
            #[cfg(not(unix))]
            ui.label(NO_SPACENAVD);
        });
    });
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Puck, frame};
    use std::time::{Duration, Instant};
    use ve_spacemouse::{Config, Event, FakeSpacenavd};

    /// A push of the puck through a fake spacenavd reaches the timelines as the content's motion: the real client,
    /// the shared default mapping.
    #[test]
    fn a_push_of_the_puck_reaches_the_timelines() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let daemon = FakeSpacenavd::start(dir.path().join("spnav.sock")).expect("the fake spacenavd listens");
        let ctx = egui::Context::default();
        let _puck = Puck::start(&ctx, daemon.path().to_owned(), Config::none());
        assert!(daemon.wait_for_clients(1, Duration::from_secs(5)), "the client connects");
        let step = |ctx: &egui::Context| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| frame(ui.ctx()));
            out.textures_delta.clear(); // no painter here
            sw_timeline_ui::given_puck(ctx)
        };
        assert_eq!(step(&ctx), None, "a puck at rest asks nothing");
        daemon.send(Event::Motion { axes: [300, 0, 0, 0, 0, 0], period_ms: 16 });
        let until = Instant::now() + Duration::from_secs(5);
        let given = loop {
            if let Some(given) = step(&ctx) {
                break given;
            }
            assert!(Instant::now() < until, "the push arrives");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(given.pan_px_per_s.x != 0.0, "a slide pans: {given:?}");
    }
}
