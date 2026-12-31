//! The tracks of a program on the timeline of the real app without a window, each test with sockets of its own.

mod away;
mod values;

use core::time::Duration;
use std::path::PathBuf;
use std::time::Instant;
use sw_app_testkit::{App, Shown};
use sw_client::Options;
use sw_own_tracks::{Mode, OwnTracks, Value};
use tempfile::TempDir;
use ww_si::Millis;

/// The wait after which a condition that never comes fails its test.
const WAIT_MAX: Duration = Duration::from_secs(20);

/// [WAIT_MAX] for a call that takes a limit.
const LIMIT: Millis<u32> = Millis::new(20_000);

/// The folder an app listens in, whichever app that is now.
struct Place {
    folder: TempDir,
}

impl Place {
    fn new() -> Self {
        Self { folder: tempfile::tempdir().expect("a scratch folder") }
    }

    fn dir(&self) -> PathBuf {
        self.folder.path().join("scopewright")
    }

    /// Starts an app.
    fn app(&self) -> App {
        App::start(&self.dir()).expect("the app starts")
    }

    /// How a program called "supply test" connects, outside any tile.
    fn options(&self) -> Options {
        Options::new("supply test").in_dir(self.dir()).in_tile(None, None)
    }

    /// The program "supply test".
    fn program(&self, mode: Mode) -> OwnTracks {
        OwnTracks::open(&self.options(), mode).expect("the app is there")
    }
}

/// A text as a value.
fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// The track `name` of `app`.
fn shown(app: &App, name: &str) -> Shown {
    let tracks = app.tracks().expect("the tracks read");
    let names: Vec<&str> = tracks.iter().map(|track| track.name.as_str()).collect();
    let found = tracks.iter().find(|track| track.name == name);
    found.unwrap_or_else(|| panic!("no track {name}, only {names:?}")).clone()
}

/// The lines of the items of the track `name`.
fn lines(app: &App, name: &str) -> Vec<String> {
    shown(app, name).items.into_iter().map(|(_, line)| line).collect()
}

/// The numbers of the track `name`.
fn numbers(app: &App, name: &str) -> Vec<f64> {
    shown(app, name).numbers.into_iter().map(|(_, number)| number).collect()
}

/// Waits until `ready`, and fails the test naming `what` when that takes [WAIT_MAX].
fn until(what: &str, ready: impl Fn() -> bool) {
    let end = Instant::now() + WAIT_MAX;
    while !ready() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
