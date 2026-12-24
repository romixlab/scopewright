//! A project whose timeline is heavy, in an OS window of its own on a thread of its own, does not slow the main window
//! (PLAT-8, vhrd_egui PLT-25): `examples/windows_apart.rs` in a headless sway of the test's own.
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
/// The rates of a window at the display's, in frames a second: the headless output runs at 60 Hz.
const DISPLAYS: std::ops::Range<f64> = 40.0..75.0;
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
    command.env("XDG_RUNTIME_DIR", runtime);
    command
}

/// A headless sway in `runtime`, and the name of its display.
fn sway(runtime: &Path) -> (Running, String) {
    let config = runtime.join("config");
    std::fs::write(&config, "xwayland disable\n").expect("write sway's config");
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

/// The app with `lanes` sound lanes in the one project's window and a tile that takes `slow` ms to draw; its lines.
fn app(runtime: &Path, display: &str, (lanes, slow): (usize, usize)) -> (Running, Receiver<Counts>) {
    let tests = std::env::current_exe().expect("the test's own path");
    let program = tests.parent().and_then(Path::parent).expect("target/debug/deps").join("examples/windows_apart");
    let folder = runtime.join("projects");
    std::fs::create_dir(&folder).expect("a folder for the projects");
    let mut command = apart(program, runtime);
    command
        .arg(&folder)
        .arg(lanes.to_string())
        .arg(slow.to_string())
        .arg("1")
        .env("WAYLAND_DISPLAY", display);
    let mut process = Running(command.stdout(Stdio::piped()).spawn().expect("start examples/windows_apart"));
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

/// Frames a second of the main window and the project's, over [LINES] lines in which both drew.
#[derive(Debug, Clone, Copy)]
struct Rates {
    main: f64,
    project: f64,
    /// The longest time between two frames of the main window, in ms.
    gap: f64,
}

/// The first rates that are `good`.
fn rates(lines: &Receiver<Counts>, good: impl Fn(Rates) -> bool) -> Rates {
    let start = Instant::now();
    let (mut seen, mut last) = (Vec::<Counts>::new(), None);
    loop {
        assert!(start.elapsed() < PATIENCE, "the rates are still {last:?}");
        let counts = lines.recv_timeout(PATIENCE).expect("the app tells its counts");
        if counts["project"] == 0.0 {
            continue;
        }
        seen.push(counts);
        let Some([first, .., now]) = seen.len().checked_sub(LINES).map(|from| &seen[from..]) else {
            continue;
        };
        let seconds = (now["ms"] - first["ms"]) / 1000.0;
        let rate = |name: &str| (now[name] - first[name]) / seconds;
        let gap = seen[seen.len() - LINES..].iter().map(|counts| counts["gap"]).fold(0.0, f64::max);
        let rates = Rates { main: rate("main"), project: rate("project"), gap };
        if good(rates) {
            return rates;
        }
        last = Some(rates);
    }
}

/// Runs the app with a project of `load` until the rates are `good`, and prints them.
fn measure(load: (usize, usize), good: impl Fn(Rates) -> bool) {
    if let Some(what) = missing() {
        println!("skipped: {what} missing");
        return;
    }
    let runtime = tempfile::tempdir().expect("a runtime folder");
    let (_sway, display) = sway(runtime.path());
    let (_app, lines) = app(runtime.path(), &display, load);
    let got = rates(&lines, good);
    let Rates { main, project, gap } = got;
    println!("main {main:.0}, project {project:.0} frames/s, longest gap {gap:.0} ms");
}

#[test]
fn a_project_window_slow_to_draw_leaves_the_main_one_at_the_displays_rate() {
    measure((8, 100), |rates| DISPLAYS.contains(&rates.main) && (1.0..10.0).contains(&rates.project));
}
