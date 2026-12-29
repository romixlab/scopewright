//! The desktop goes away under the app (PLAT-85): a logout, or a display server that ends or crashes.
//!
//! winit ends its event loop with a failure then, and a window that draws at that moment may panic in the graphics driver. Neither
//! is a crash of the app: [outlived] tells them apart by the socket of the display server, and [end] closes the open projects.
//! The app exits with [sw_launch::DESKTOP_ENDED], for which the launcher writes no crash note, and the next start says what was
//! and offers to open the projects that were open.

use core::time::Duration;
use std::ffi::OsString;
use std::io::Read as _;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};
use sw_commands::Commands;

/// How long a display server that ends may still answer after it let the app go.
const GOING: Duration = Duration::from_secs(1);
/// How often it is asked meanwhile.
const ASK_EVERY: Duration = Duration::from_millis(50);
/// How long the open projects may take to close: far less than a logout waits.
const CLOSING_MAX: Duration = Duration::from_secs(5);
/// The file in the app's folder that tells the next start, with the paths of the projects that were open.
const NOTE: &str = "desktop-ended";
/// Most bytes read of it: more than the longest paths of all the sessions open at once take.
const NOTE_BYTES_MAX: u64 = 256 * 1024;
/// What the next start says.
pub(crate) const TOLD: &str = "The desktop ended its connection to the last run, as at a logout, so the app closed. What was open is kept";

/// Which file a socket is: its device, its number there, and when it was made, as a number is given again.
type Made = (u64, u64, Option<SystemTime>);

/// The display server that shows the app, by its socket.
#[derive(Clone, Debug)]
pub(crate) struct Display {
    socket: PathBuf,
    made: Made,
}

impl Display {
    /// The one of this process; `None` where there is none, or where it is not on this PC or not told by a socket.
    pub(crate) fn of_process() -> Option<Self> {
        Self::at(socket(|name| std::env::var_os(name).filter(|value| !value.is_empty()))?)
    }

    /// The one behind `socket`, when it is there.
    fn at(socket: PathBuf) -> Option<Self> {
        let made = made(&socket)?;
        Some(Self { socket, made })
    }

    /// Whether it is gone: its socket is, nobody listens there, or another server made a new one.
    fn is_gone(&self) -> bool {
        made(&self.socket) != Some(self.made) || !answers(&self.socket)
    }

    /// Whether it is gone, or goes within [GOING].
    fn is_going(&self) -> bool {
        let since = Instant::now();
        loop {
            if self.is_gone() {
                return true;
            }
            if since.elapsed() >= GOING {
                return false;
            }
            std::thread::sleep(ASK_EVERY);
        }
    }
}

/// The socket of the display server that winit takes with the variables `var` reads: Wayland's before X11's.
fn socket(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if var("WAYLAND_SOCKET").is_some() {
        return None; // a connection made before, whose server has no name
    }
    if let Some(name) = var("WAYLAND_DISPLAY") {
        // a whole path stays as it is
        return var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default().join(name).into();
    }
    let shown = var("DISPLAY")?.into_string().ok()?;
    let number = shown.strip_prefix("unix:").or_else(|| shown.strip_prefix(':'))?;
    let number: u32 = number.split('.').next()?.parse().ok()?;
    Some(Path::new("/tmp/.X11-unix").join(format!("X{number}")))
}

#[cfg(unix)]
fn made(socket: &Path) -> Option<Made> {
    use std::os::unix::fs::MetadataExt as _;
    let file = std::fs::metadata(socket).ok()?;
    Some((file.dev(), file.ino(), file.created().ok()))
}

#[cfg(not(unix))]
const fn made(_socket: &Path) -> Option<Made> {
    None
}

/// Whether somebody listens at `socket`. Any other trouble of the connection says nothing of the server.
#[cfg(unix)]
fn answers(socket: &Path) -> bool {
    use std::io::ErrorKind;
    let tried = std::os::unix::net::UnixStream::connect(socket);
    !tried.is_err_and(|error| matches!(error.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound))
}

#[cfg(not(unix))]
const fn answers(_socket: &Path) -> bool {
    true
}

/// What `run`, which shows the app on `display`, ended with; `None` when it failed or panicked as the display went away. Any other
/// panic goes on.
pub(crate) fn outlived<E>(display: Option<&Display>, run: impl FnOnce() -> Result<(), E>) -> Option<Result<(), E>> {
    let ran = catch_unwind(AssertUnwindSafe(run));
    if !matches!(ran, Ok(Ok(()))) && display.is_some_and(Display::is_going) {
        return None;
    }
    match ran {
        Ok(ran) => Some(ran),
        Err(panic) => resume_unwind(panic),
    }
}

/// The open projects of the app, once it is made.
#[derive(Clone, Default)]
pub(crate) struct Projects(Arc<OnceLock<Commands>>);

impl Projects {
    /// Takes the `commands` that close them.
    pub(crate) fn hold(&self, commands: Commands) {
        // one app per process: a second keeps the first
        let _first = self.0.set(commands);
    }

    /// Closes them, as a stop by the system does, and gives their files. A thread of the window may hold one of them for good:
    /// it waits [CLOSING_MAX], and gives the files known before the close then.
    fn close(&self) -> Vec<PathBuf> {
        let Some(commands) = self.0.get().cloned() else { return Vec::new() };
        let (closed, wait) = sync_channel(2);
        let close = move || {
            // nobody waits any more where one is late
            let _late = closed.send(commands.project_files());
            commands.quit();
            // an untitled project has its file only now
            let _late = closed.send(commands.project_files());
        };
        let mut files = Vec::new();
        if let Err(error) = std::thread::Builder::new().name("close".to_owned()).spawn(close) {
            tracing::error!("no thread to close the projects on: {error}");
            return files;
        }
        let since = Instant::now();
        for _before_and_after in 0..2 {
            let Ok(found) = wait.recv_timeout(CLOSING_MAX.saturating_sub(since.elapsed())) else {
                logweaver_marks::warn!("the projects did not close in time");
                break;
            };
            files = found;
        }
        files
    }
}

/// Ends the app after its desktop: closes `projects`, and leaves the next start a note of them in `folder`.
pub(crate) fn end(projects: &Projects, folder: Option<&Path>) {
    logweaver_marks::warn!("the desktop ended the connection: the app closes");
    let files = projects.close();
    if let Some(folder) = folder
        && let Err(error) = write_note(folder, &files)
    {
        tracing::warn!("the next start will not say that the desktop ended: {error}");
    }
}

/// Leaves the note in `folder` that the desktop ended while the projects `files` were open.
fn write_note(folder: &Path, files: &[PathBuf]) -> std::io::Result<()> {
    // a path that is no text opens by no command
    let paths: Vec<&str> = files.iter().filter_map(|file| file.to_str()).collect();
    std::fs::write(folder.join(NOTE), serde_json::to_string(&paths)?)
}

/// The paths of the projects that were open in the last run, when the desktop ended under it; told once.
pub(crate) fn told(folder: Option<&Path>) -> Option<Vec<String>> {
    let note = folder?.join(NOTE);
    let paths = read_note(&note);
    std::fs::remove_file(&note).ok()?;
    Some(paths.unwrap_or_else(|error| {
        tracing::warn!("which projects were open as the desktop ended is not known: {error}");
        Vec::new()
    }))
}

/// The paths in `note`; none in one of a release that wrote none.
fn read_note(note: &Path) -> std::io::Result<Vec<String>> {
    let mut text = String::new();
    std::fs::File::open(note)?.take(NOTE_BYTES_MAX).read_to_string(&mut text)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_str(&text)?)
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Display, NOTE, Projects, TOLD, end, outlived, socket, told, write_note};
    use std::ffi::OsString;
    use std::os::unix::net::UnixListener;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::{Path, PathBuf};

    /// A display server at `path`, and what the app knows of it.
    fn server(path: &Path) -> (UnixListener, Display) {
        let server = UnixListener::bind(path).expect("a socket");
        (server, Display::at(path.to_path_buf()).expect("it is there"))
    }

    /// How the event loop ends when it loses its connection, by the server's fault or its own.
    fn fails() -> Result<(), &'static str> {
        Err("Exit Failure: 1")
    }

    fn panics() -> Result<(), &'static str> {
        panic!("the graphics driver has no display")
    }

    #[test]
    fn a_run_that_ended_by_a_lost_display_is_not_told_as_a_crash_a_panic_is() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("wayland-1");
        let (running, display) = server(&path);
        let shown = Some(&display);
        assert_eq!(outlived(shown, || Ok::<_, &str>(())), Some(Ok(())), "closed by the person");
        assert_eq!(outlived(shown, fails), Some(fails()), "the server is there: the app's own fault");
        catch_unwind(AssertUnwindSafe(|| outlived(shown, panics))).expect_err("a crash of the app goes on");

        drop(running);
        assert!(path.exists(), "a server that was killed leaves its socket");
        assert_eq!(outlived(shown, fails), None);
        assert_eq!(outlived(shown, panics), None, "a window drew as the display went");
        assert_eq!(outlived(None, fails), Some(fails()), "of an unknown display nothing is known");
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(outlived(shown, fails), None, "a server that ended takes its socket along");
        let _next = server(&path);
        assert_eq!(outlived(shown, fails), None, "the next session's server is another one");
    }

    #[test]
    fn the_next_start_says_once_that_the_desktop_ended() {
        let dir = tempfile::tempdir().expect("a folder");
        assert_eq!(told(Some(dir.path())), None);
        end(&Projects::default(), Some(dir.path()));
        assert_eq!(told(Some(dir.path())), Some(Vec::new()), "it is told");
        assert!(TOLD.contains("The desktop ended its connection") && !TOLD.contains("crash"), "{TOLD}");
        assert_eq!(told(Some(dir.path())), None, "once");
    }

    #[test]
    fn the_next_start_knows_which_projects_were_open() {
        let dir = tempfile::tempdir().expect("a folder");
        let files = [PathBuf::from("/boards/pump.wwt"), PathBuf::from("/untitled/a-0.wwt")];
        write_note(dir.path(), &files).expect("written");
        let paths = files.map(|file| file.to_str().expect("text").to_owned());
        assert_eq!(told(Some(dir.path())), Some(paths.to_vec()));
        for old_or_broken in ["", "[\"/boards/pu"] {
            std::fs::write(dir.path().join(NOTE), old_or_broken).expect("written");
            assert_eq!(told(Some(dir.path())), Some(Vec::new()), "still told: {old_or_broken:?}");
        }
    }

    #[test]
    fn a_project_open_as_the_desktop_ends_is_named_to_the_next_start() {
        use scopewright::session::Session;
        use sw_api::Scopewright as _;
        use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _};
        let dir = tempfile::tempdir().expect("a folder");
        let session = Session::on_files("roman", [1; 16], dir.path().to_owned(), sw_commands::Limits::default()).expect("a session");
        let file = dir.path().join("pump.wwt").to_str().expect("text").to_owned();
        let path = ProjectPathOwned(wire_weaver::prelude::MaxLen::new(file.clone()).expect("short"));
        let saved = session.served();
        let save = async { saved.session().project().save_as(&wire_weaver::CallContext::local(), path).await };
        futures_lite::future::block_on(save).expect("saved");
        let projects = Projects::default();
        projects.hold(session.commands().clone());
        end(&projects, Some(dir.path()));
        assert_eq!(told(Some(dir.path())), Some(vec![file]));
    }

    #[test]
    fn the_socket_is_the_one_winit_connects_to() {
        let of = |vars: &[(&str, &str)]| {
            let found = |name: &str| vars.iter().find(|(known, _)| *known == name).map(|(_, value)| OsString::from(value));
            socket(found)
        };
        let wayland = ("WAYLAND_DISPLAY", "wayland-1");
        let run = ("XDG_RUNTIME_DIR", "/run/user/1000");
        assert_eq!(of(&[wayland, run, ("DISPLAY", ":0")]), Some(PathBuf::from("/run/user/1000/wayland-1")));
        assert_eq!(of(&[("WAYLAND_DISPLAY", "/tmp/w"), run]), Some(PathBuf::from("/tmp/w")));
        assert_eq!(of(&[("WAYLAND_SOCKET", "5"), wayland, run]), None);
        assert_eq!(of(&[("DISPLAY", ":1.0")]), Some(PathBuf::from("/tmp/.X11-unix/X1")));
        assert_eq!(of(&[("DISPLAY", "far:10.0")]), None, "a display of another PC");
        assert_eq!(of(&[]), None);
    }
}
