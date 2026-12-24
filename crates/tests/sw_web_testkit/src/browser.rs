//! The browsers of the tests: headless, each with a profile of its own, ended when dropped.

use crate::display::Display;
use std::fs::File;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A browser the tests know to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Chromium or Chrome.
    Chromium,
    /// Firefox.
    Firefox,
}

/// What the browser is set up to draw with. Both draw on the CPU: a test needs no graphics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// WebGL2.
    WebGl,
    /// WebGPU, which only Chromium offers headless.
    WebGpu,
}

impl Kind {
    fn programs(self) -> &'static [&'static str] {
        match self {
            // Chrome first: Ubuntu lets its package make a sandbox, and may refuse one to a Chromium put there by hand.
            Self::Chromium => &["google-chrome", "chromium", "chromium-browser"],
            Self::Firefox => &["firefox"],
        }
    }
}

/// What the browser prints, in its profile.
const TOLD: &str = "told.log";

/// Most lines of what the browser printed that a failure shows.
const LINES_MAX: usize = 20;

/// A running browser with one page open.
pub struct Browser {
    process: Child,
    /// Ended after the browser.
    _display: Option<Display>,
    /// Removed after the browser ended.
    profile: tempfile::TempDir,
}

impl Browser {
    /// Opens `url` in a headless `kind`; `None` when the browser is not installed, or for Firefox `Xvfb`.
    ///
    /// # Panics
    ///
    /// When there is no room for its profile.
    #[must_use]
    pub fn open(kind: Kind, backend: Backend, url: &str) -> Option<Self> {
        let profile = tempfile::tempdir().expect("a folder for the profile");
        let display = match kind {
            Kind::Chromium => None,
            Kind::Firefox => Some(Display::start()?),
        };
        kind.programs()
            .iter()
            .find_map(|program| {
                let mut command = Command::new(program);
                match kind {
                    Kind::Chromium => chromium(&mut command, backend, profile.path()),
                    Kind::Firefox => firefox(&mut command, profile.path(), display.as_ref()),
                }
                command.arg(url).stdin(Stdio::null()).stdout(Stdio::null());
                command.stderr(File::create(profile.path().join(TOLD)).expect("the profile is writable"));
                command.spawn().ok()
            })
            .map(|process| Self { process, _display: display, profile })
    }
}

impl Browser {
    /// Whether it still runs, and the last lines it printed: what a test says when no page came.
    #[must_use]
    pub fn state(&mut self) -> String {
        let runs = match self.process.try_wait() {
            Ok(None) => "the browser still runs".to_owned(),
            Ok(Some(status)) => format!("the browser ended with {status}"),
            Err(error) => format!("the browser's state is not known: {error}"),
        };
        let told = std::fs::read(self.profile.path().join(TOLD)).unwrap_or_default();
        let told = String::from_utf8_lossy(&told);
        let lines: Vec<&str> = told.lines().collect();
        let last = lines.get(lines.len().saturating_sub(LINES_MAX)..).unwrap_or_default();
        format!("{runs}; it printed last:\n{}", last.join("\n"))
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // One that ended by itself is what this wants too.
        self.process.kill().ok();
        self.process.wait().ok();
    }
}

fn chromium(command: &mut Command, backend: Backend, profile: &Path) {
    command
        .args([
            "--headless=new",
            "--no-first-run",
            "--disable-extensions",
            "--disable-background-networking",
        ])
        .args(["--window-size=1280,800", "--enable-unsafe-swiftshader"])
        .arg(format!("--user-data-dir={}", profile.display()));
    match backend {
        Backend::WebGl => command.arg("--use-angle=swiftshader"),
        // Without the last two a canvas of WebGPU stays blank on the CPU: Chromium has no memory to share for it.
        Backend::WebGpu => command.args([
            "--enable-unsafe-webgpu",
            "--use-webgpu-adapter=swiftshader",
            "--enable-features=Vulkan",
            "--use-vulkan=swiftshader",
            "--use-angle=swiftshader",
        ]),
    };
}

/// The settings of Firefox's profile: WebGL also without a graphics card, no page of its own, no telemetry.
const FIREFOX_PREFS: &str = r#"
user_pref("webgl.force-enabled", true);
user_pref("webgl.forbid-software", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("app.update.enabled", false);
"#;

fn firefox(command: &mut Command, profile: &Path, display: Option<&Display>) {
    std::fs::write(profile.join("user.js"), FIREFOX_PREFS).expect("the profile is writable");
    command.args(["--headless", "--no-remote", "--window-size=1280,800", "--profile"]).arg(profile);
    if let Some(display) = display {
        command.env("DISPLAY", &display.name).env_remove("WAYLAND_DISPLAY");
    }
}
