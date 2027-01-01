//! What the shell completes: projects, their tracks, formats. A project that does not open, or a window that does not
//! answer in time, completes nothing.

use super::{open_project, stored};
use crate::told::Told;
use clap_complete::engine::{CompletionCandidate, PathCompleter, ValueCompleter as _};
use core::time::Duration;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use sw_serve::Window;
use vc_complete::{comp_words, filtered};
use vc_ui::ExitError;

/// The longest a Tab waits for the running windows.
const WAIT_MAX: Duration = Duration::from_secs(2);
/// The extension of a project's file.
const PROJECT: &str = "wwt";

/// The FILE, or the TRACK of the project given with `--project`.
pub fn files(typed: &OsStr) -> Vec<CompletionCandidate> {
    let words = comp_words();
    if after(&words, "--project").is_some() {
        return of_tracks(&words, typed);
    }
    PathCompleter::any().filter(|path| is_project(path)).complete(typed)
}

/// The TRACK of the FILE given.
pub fn tracks(typed: &OsStr) -> Vec<CompletionCandidate> {
    of_tracks(&comp_words(), typed)
}

/// The formats.
pub fn formats(typed: &OsStr) -> Vec<CompletionCandidate> {
    filtered(stored::formats().unwrap_or_default(), typed)
}

/// The projects open in the running windows.
pub fn projects(typed: &OsStr) -> Vec<CompletionCandidate> {
    let window = window(&comp_words());
    let open = asked(async |told: &Told<'_>| open_project::projects(window, told).await);
    filtered(open.unwrap_or_default(), typed)
}

/// The numbers of the projects open in the running windows, as the commands name them.
pub fn numbers(typed: &OsStr) -> Vec<CompletionCandidate> {
    let window = after(&comp_words(), "--app").and_then(|app| app.parse().ok());
    let open = asked(async |told: &Told<'_>| open_project::numbers(window, told).await);
    filtered(open.unwrap_or_default(), typed)
}

/// The files of projects, and the projects open in the running windows.
pub fn files_and_projects(typed: &OsStr) -> Vec<CompletionCandidate> {
    let mut all = PathCompleter::any().filter(|path| is_project(path)).complete(typed);
    all.extend(projects(typed));
    all
}

/// The windows that run, for the completion of `--window`.
pub fn windows() -> Vec<CompletionCandidate> {
    let running = sw_serve::socket_dir().map(|dir| sw_serve::running(&dir)).unwrap_or_default();
    running
        .into_iter()
        .map(|window| vc_complete::cand(window.to_string(), "a running window"))
        .collect()
}

/// The tracks of the project that `words`, a command line, names.
fn of_tracks(words: &[String], typed: &OsStr) -> Vec<CompletionCandidate> {
    let names = if let Some(project) = after(words, "--project") {
        let window = window(words);
        asked(async |told: &Told<'_>| open_project::names((&project, window), told).await)
    } else {
        file(words).and_then(|file| stored::names(&file).ok())
    };
    filtered(names.unwrap_or_default().into_iter().map(|name| (name, String::new())), typed)
}

/// What `ask` answers in time; `None` else.
fn asked<T>(ask: impl AsyncFnOnce(&Told<'_>) -> Result<T, ExitError>) -> Option<T> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    // nothing is said while a line is typed
    let mut unsaid = std::io::sink();
    let told = Told::new(&mut unsaid);
    runtime.block_on(async { tokio::time::timeout(WAIT_MAX, ask(&told)).await }).ok()?.ok()
}

/// The value of the option `name` in `words`; `None` where it is not given or not typed yet.
fn after(words: &[String], name: &str) -> Option<String> {
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let value = match word.strip_prefix(name) {
            Some("") => words.next().cloned(),
            Some(rest) => rest.strip_prefix('=').map(str::to_owned),
            None => None,
        };
        if value.as_ref().is_some_and(|value| !value.is_empty()) {
            return value;
        }
    }
    None
}

fn window(words: &[String]) -> Option<Window> {
    after(words, "--window")?.parse().ok()
}

/// The project's file in `words`.
fn file(words: &[String]) -> Option<PathBuf> {
    let whole = |word: &String| match (word.strip_prefix("~/"), std::env::home_dir()) {
        // the shell hands on the line as it is typed
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(word),
    };
    words.iter().map(whole).find(|path| is_project(path) && path.is_file())
}

fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(PROJECT))
}

#[cfg(test)]
mod tests {
    use super::after;

    #[test]
    fn an_option_is_found_in_both_forms() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(after(&words("scopewright export --project bench S"), "--project").as_deref(), Some("bench"));
        assert_eq!(after(&words("scopewright export --project=bench S"), "--project").as_deref(), Some("bench"));
        assert_eq!(after(&words("scopewright export --project"), "--project"), None);
        assert_eq!(after(&words("scopewright export --projects bench"), "--project"), None);
    }
}
