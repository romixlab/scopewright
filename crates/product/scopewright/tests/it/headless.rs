//! Apps in a headless sway of a test's own, and the rates they tell of their windows (PLAT-8).
//!
//! The compositor gets a runtime folder of its own and no input or output devices, so nothing of the desktop the test
//! runs on is touched. Without sway or a GPU to render on the test says so and passes.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

/// How long a state may take to be reached; a fast PC needs some seconds.
const PATIENCE: Duration = Duration::from_secs(60);
/// The rates of a window at the display's, in frames a second, on an output at 60 Hz.
pub(crate) const DISPLAYS: std::ops::Range<f64> = 40.0..75.0;
/// The same at 120 Hz.
pub(crate) const FAST_DISPLAYS: std::ops::Range<f64> = 95.0..135.0;
/// The lines a rate is taken over, one each 100 ms.
const LINES: usize = 20;

fn has(tool: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| dir.join(tool).is_file())
}

/// The first entry of `dir` whose name starts with `start` and is no lock.
fn find(dir: &Path, start: &str) -> Option<PathBuf> {
    let paths = std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path());
    let fits = |name: &std::ffi::OsStr| name.to_string_lossy().starts_with(start) && !name.to_string_lossy().ends_with(".lock");
    paths.into_iter().find(|path| path.file_name().is_some_and(fits))
}

/// Why the test cannot run here.
fn missing() -> Option<&'static str> {
    if !has("sway") {
        return Some("sway");
    }
    find(Path::new("/dev/dri"), "renderD").is_none().then_some("a GPU render node")
}

/// The screen of a test, and what happens to the main window on it once everything drew and all input is in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Screen {
    /// Its frames a second.
    pub(crate) hz: u32,
    pub(crate) main: Main,
}

/// Where the main window is while the rates are taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Main {
    /// Beside the other window.
    Shown,
    /// On a workspace not shown.
    Elsewhere,
    /// On sway's scratchpad, on no output: the nearest to minimized, which sway does not have.
    Scratchpad,
    /// In a tab behind the other window's.
    TabBehind,
}

impl Main {
    /// What sway is told to bring it there. Each window opened after the main one has a longer title.
    const fn commands(self) -> &'static str {
        match self {
            Self::Shown => "",
            Self::Elsewhere => r#"[title="^Scopewright$"] move container to workspace 2; workspace 1"#,
            Self::Scratchpad => r#"[title="^Scopewright$"] move container to scratchpad"#,
            Self::TabBehind => r#"[title="^Scopewright$"] layout tabbed; [title="^Scopewright .+"] focus"#,
        }
    }
}

/// A process that ends with the test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // it may have ended by itself: nothing to do then
        let _ended = self.0.kill();
        let _status = self.0.wait();
    }
}

/// A command that knows nothing of the desktop the test runs on, only of the folder `runtime`.
fn apart(program: impl AsRef<std::ffi::OsStr>, runtime: &Path) -> Command {
    let mut command = Command::new(program);
    for var in [
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
        "DISPLAY",
        "SWAYSOCK",
        "HYPRLAND_INSTANCE_SIGNATURE",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        command.env_remove(var);
    }
    for var in [
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
    ] {
        command.env(var, runtime);
    }
    command
}

/// Tells the sway in `runtime` to run `commands`, again until each finds its window: one may still open.
fn tell(runtime: &Path, commands: &str) {
    let socket = find(runtime, "sway-ipc").expect("sway's socket");
    let start = Instant::now();
    loop {
        let done = apart("swaymsg", runtime)
            .arg("--socket")
            .arg(&socket)
            .arg(commands)
            .output()
            .expect("start swaymsg");
        if done.status.success() {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "{commands}: {}", String::from_utf8_lossy(&done.stdout));
    }
}

/// A headless sway in `runtime` with an output at `hz`, and the name of its display.
fn sway(runtime: &Path, hz: u32) -> (Running, String) {
    let config = runtime.join("config");
    let text = format!("xwayland disable\noutput HEADLESS-1 mode --custom 1920x1080@{hz}Hz\n");
    std::fs::write(&config, text).expect("write sway's config");
    let mut command = apart("sway", runtime);
    command
        .arg("--config")
        .arg(&config)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_LIBINPUT_NO_DEVICES", "1");
    let process = Running(command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start sway"));
    let start = Instant::now();
    loop {
        if let Some(display) = find(runtime, "wayland-") {
            return (process, display.file_name().expect("a socket's name").to_string_lossy().into_owned());
        }
        assert!(start.elapsed() < PATIENCE, "sway opens no display");
        std::thread::yield_now();
    }
}

type Counts = BTreeMap<String, f64>;

/// The example `name` with `args` after a folder for its projects; its lines.
fn app(runtime: &Path, display: &str, (name, args): (&str, &[&str])) -> (Running, Receiver<Counts>) {
    // beside the app's binary: the test's own path may be in a build folder of its own
    let examples = Path::new(env!("CARGO_BIN_EXE_scopewright")).with_file_name("examples");
    let folder = runtime.join("projects");
    std::fs::create_dir(&folder).expect("a folder for the projects");
    let mut command = apart(examples.join(name), runtime);
    command.arg(&folder).args(args).env("WAYLAND_DISPLAY", display);
    let mut process = Running(command.stdout(Stdio::piped()).spawn().expect("start the example"));
    let out = process.0.stdout.take().expect("its output is piped");
    let (sender, lines) = sync_channel(LINES);
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let pairs = line.split(' ').filter_map(|pair| pair.split_once('='));
            let counts = pairs.filter_map(|(name, count)| Some((name.to_owned(), count.parse().ok()?)));
            if sender.send(counts.collect()).is_err() {
                return;
            }
        }
    });
    (process, lines)
}

/// Frames a second of the main window and of the part measured, over [LINES] lines after both drew.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rates {
    pub(crate) main: f64,
    pub(crate) part: f64,
    /// How often the main window's logic ran, a second, where the example tells it.
    pub(crate) logic: Option<f64>,
    /// The longest time between two frames, in ms, as the example tells it.
    pub(crate) gap: f64,
}

/// Waits until the part of name `part` drew and the app took all its input.
fn drew(lines: &Receiver<Counts>, part: &str) {
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < PATIENCE, "{part} draws nothing");
        let counts = lines.recv_timeout(PATIENCE).expect("the app tells its counts");
        if counts[part] > 0.0 && counts.get("inputs").is_none_or(|&left| left == 0.0) {
            return;
        }
    }
}

/// The first rates that are `good`, `part` the name of the part's count.
fn rates(lines: &Receiver<Counts>, part: &str, good: impl Fn(Rates) -> bool) -> Rates {
    let start = Instant::now();
    let (mut seen, mut last) = (Vec::<Counts>::new(), None);
    loop {
        assert!(start.elapsed() < PATIENCE, "the rates are still {last:?}");
        let counts = lines.recv_timeout(PATIENCE).expect("the app tells its counts");
        seen.push(counts);
        let Some([first, .., now]) = seen.len().checked_sub(LINES).map(|from| &seen[from..]) else {
            continue;
        };
        let seconds = (now["ms"] - first["ms"]) / 1000.0;
        let rate = |name: &str| (now[name] - first[name]) / seconds;
        let gap = seen[seen.len() - LINES..].iter().map(|counts| counts["gap"]).fold(0.0, f64::max);
        let logic = now.contains_key("logic").then(|| rate("logic"));
        let rates = Rates { main: rate("main"), part: rate(part), logic, gap };
        if good(rates) {
            return rates;
        }
        last = Some(rates);
    }
}

/// Runs `example`, a name and its arguments, until the rates of the main window and `part` are `good`, and prints them.
pub(crate) fn measure(example: (&str, &[&str]), part: &str, good: impl Fn(Rates) -> bool) {
    measure_on(Screen { hz: 60, main: Main::Shown }, example, part, good);
}

/// [measure] on `screen`.
pub(crate) fn measure_on(screen: Screen, example: (&str, &[&str]), part: &str, good: impl Fn(Rates) -> bool) {
    if let Some(what) = missing() {
        println!("skipped: {what} missing");
        return;
    }
    let runtime = tempfile::tempdir().expect("a runtime folder");
    let (_sway, display) = sway(runtime.path(), screen.hz);
    let (_app, lines) = app(runtime.path(), &display, example);
    drew(&lines, part);
    if screen.main != Main::Shown {
        tell(runtime.path(), screen.main.commands());
    }
    let got = rates(&lines, part, good);
    println!("{screen:?}: {got:.0?}");
}
