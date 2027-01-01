//! Which running app a call goes to.

use super::NAME;
use crate::agent::{Agent, strange};
use crate::told::Told;
use core::time::Duration;
use serde_json::json;
use sw_serve::{Seen, Window};
use tokio::time::timeout;
use vc_ui::{Exit, ExitError};

/// The longest wait for the names of the projects of one app.
const NAMES_WAIT_MAX: Duration = Duration::from_secs(3);
/// The extension of a project's file, which its name may leave out.
const PROJECT: &str = ".wwt";

/// The window that `app` names: a window's number, a process or an open project. `None` leaves it to the bridge, as in
/// `scopewright mcp`: to the tile this program runs in, or to say that no app runs.
pub(super) async fn chosen(app: Option<&str>, told: &Told<'_>) -> Result<Option<Window>, ExitError> {
    let Some(app) = app else {
        let is_in_tile = sw_serve::is_in_tile().map_err(|error| Exit::FAILURE.error(error.to_string()))?;
        return if is_in_tile { Ok(None) } else { only(told).await };
    };
    if let Ok(window) = app.parse() {
        return Ok(Some(window));
    }
    let running = running().await?;
    if running.is_empty() {
        return Ok(None);
    }
    let found = match app.parse::<u32>() {
        Ok(pid) => running.iter().filter(|seen| seen.pid == Some(pid)).copied().collect(),
        Err(_) => having(app, &running, told).await,
    };
    one_of(app, found, &running, told).await
}

/// Those of `windows` in which the project `name` is open. One that does not tell its projects is not among them.
async fn having(name: &str, windows: &[Seen], told: &Told<'_>) -> Vec<Seen> {
    let mut with = Vec::new();
    for seen in windows {
        let projects = projects(seen.window, told).await.unwrap_or_default();
        if projects.iter().any(|open| bare(open) == bare(name)) {
            with.push(*seen);
        }
    }
    with
}

/// The only app that runs; several are an error that names them.
async fn only(told: &Told<'_>) -> Result<Option<Window>, ExitError> {
    let running = running().await?;
    match running[..] {
        [] => Ok(None),
        [one] => Ok(Some(one.window)),
        _ => Err(Exit::BAD_ARGS.error(format!("several apps run, give --app: {}", told_of(&running, told).await))),
    }
}

/// The one window of `found`, which `app` names among those `running`.
async fn one_of(app: &str, found: Vec<Seen>, running: &[Seen], told: &Told<'_>) -> Result<Option<Window>, ExitError> {
    let (why, which) = match found[..] {
        [one] => return Ok(Some(one.window)),
        [] => (format!("no running app is {app}"), running),
        _ => (format!("{app} names several windows, give --app with the number of one"), &found[..]),
    };
    Err(Exit::BAD_ARGS.error(format!("{why}: {}", told_of(which, told).await)))
}

/// The windows that run.
async fn running() -> Result<Vec<Seen>, ExitError> {
    let dir = sw_serve::socket_dir()
        .map_err(|error| Exit::FAILURE.error("the folder of the windows' sockets cannot be used").with_source(error))?;
    sw_serve::seen(&dir, NAME)
        .await
        .map_err(|error| Exit::FAILURE.error("the running apps cannot be looked for").with_source(error))
}

/// Each of `windows` with its process and its projects, on one line.
async fn told_of(windows: &[Seen], told: &Told<'_>) -> String {
    let mut all = Vec::new();
    for seen in windows {
        let projects = projects(seen.window, told).await;
        all.push(line(*seen, projects.as_deref().ok()));
    }
    all.join("; ")
}

/// The window `seen` in words, with the names of its `projects` where they are known.
fn line(seen: Seen, projects: Option<&[String]>) -> String {
    let pid = seen.pid.map(|pid| format!(" (PID {pid})")).unwrap_or_default();
    let open = match projects {
        None => "with projects it does not tell".to_owned(),
        Some([]) => "without a project".to_owned(),
        Some(names) => format!("with {}", names.join(", ")),
    };
    format!("window {}{pid} {open}", seen.window)
}

/// The names of the projects open in `window`.
async fn projects(window: Window, told: &Told<'_>) -> Result<Vec<String>, ExitError> {
    let asking = async { Agent::connect(NAME, window, told).await?.query("session.list", json!({}), told).await };
    let late = || Exit::FAILURE.error(format!("window {window} does not answer"));
    let open = timeout(NAMES_WAIT_MAX, asking).await.unwrap_or_else(|_late| Err(late()))?;
    let open = open.as_array().ok_or_else(|| strange("session.list"))?;
    Ok(open.iter().filter_map(|project| project["name"].as_str()).map(str::to_owned).collect())
}

/// The name of a project without its extension.
fn bare(name: &str) -> &str {
    name.strip_suffix(PROJECT).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::{Seen, Window, line};

    #[test]
    fn a_window_is_told_with_what_is_known_of_it() {
        let window = Window::new(2).expect("a number");
        let names = ["bench".to_owned(), "motor".to_owned()];
        assert_eq!(line(Seen { window, pid: Some(41) }, Some(&names)), "window 2 (PID 41) with bench, motor");
        assert_eq!(line(Seen { window, pid: None }, None), "window 2 with projects it does not tell");
    }
}
