//! What a report says of this PC, and the names it leaves out.

use eframe::egui_wgpu::RenderState;
use std::time::{SystemTime, UNIX_EPOCH};
use sw_report::{NameError, Names, Versions};
use ve_basics::BuildInfo;
use vhrd_report::{App, UtcSeconds};

use crate::names::APP_ID;

/// What a report says of the app and this PC by itself, read as the report is opened.
#[derive(Debug, Clone)]
pub struct ReportFacts {
    /// The app and its build.
    pub app: App,
    /// The time.
    pub time: UtcSeconds,
    /// What it runs as.
    pub versions: Versions,
    /// What of this PC no report shows. Without it there are no log lines and nothing of an area as text.
    pub names: Result<Names, NameError>,
    /// The last log lines, oldest first, as the log has them.
    pub lines: Vec<String>,
}

impl ReportFacts {
    /// Those of this PC now; `render` is the main window's.
    pub(super) fn now(build: &BuildInfo, render: Option<&RenderState>) -> Self {
        Self {
            app: app(build),
            time: now(),
            versions: versions(build, render),
            names: names(),
            lines: last_lines(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn last_lines() -> Vec<String> {
    crate::logging::last_lines()
}

/// A browser page keeps no log.
#[cfg(target_arch = "wasm32")]
fn last_lines() -> Vec<String> {
    Vec::new()
}

/// The names of this PC, which no log line shows.
///
/// # Errors
///
/// [NameError] for the one the system does not tell: a report then has no log lines.
#[cfg(not(target_arch = "wasm32"))]
fn names() -> Result<Names, NameError> {
    let home = std::env::home_dir().ok_or(NameError::NoHome)?;
    let user = ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|user| !user.is_empty()));
    // a service has no such variable, and most homes are named after their user
    let user = user.or_else(|| Some(home.file_name()?.to_string_lossy().into_owned()));
    Names::new(&home.to_string_lossy(), &user.ok_or(NameError::NoUser)?, &host().ok_or(NameError::NoHost)?)
}

#[cfg(target_arch = "wasm32")]
fn names() -> Result<Names, NameError> {
    Err(NameError::NoHost)
}

#[cfg(unix)]
fn host() -> Option<String> {
    let name = rustix::system::uname();
    Some(name.nodename().to_string_lossy().into_owned())
}

#[cfg(windows)]
fn host() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

/// The app as a report names it.
fn app(build: &BuildInfo) -> App {
    App {
        id: APP_ID.to_owned(),
        version: build.version.to_owned(),
        commit: build.git_sha.to_owned(),
    }
}

/// The clock of this PC; 1970 for one set before that.
fn now() -> UtcSeconds {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UtcSeconds(since.as_secs()).min(UtcSeconds::MAX)
}

/// What the app runs on; `render` is the main window's.
fn versions(build: &BuildInfo, render: Option<&RenderState>) -> Versions {
    let adapter = render.map(|render| render.adapter.get_info());
    Versions {
        app: build.version.to_owned(),
        commit: build.git_sha.to_owned(),
        system: system(),
        gpu: adapter
            .as_ref()
            .map(|adapter| format!("{} ({} {})", adapter.name, adapter.driver, adapter.driver_info)),
        renderer: adapter.map(|adapter| adapter.backend.to_string()),
    }
}

/// The system with its version where it tells one, and the processor's kind.
fn system() -> String {
    let named = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/etc/os-release").ok().and_then(|text| os_release(&text))
    } else {
        None
    };
    format!("{}, {}", named.as_deref().unwrap_or(std::env::consts::OS), std::env::consts::ARCH)
}

/// The name in `/etc/os-release`: `PRETTY_NAME="Ubuntu 26.04 LTS"`.
fn os_release(text: &str) -> Option<String> {
    let name = text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="))?.trim().trim_matches('"');
    (!name.is_empty()).then(|| format!("Linux, {name}"))
}

#[cfg(test)]
mod tests {
    use super::os_release;

    #[test]
    fn the_system_is_named_as_it_names_itself() {
        assert_eq!(os_release("ID=x\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\n").as_deref(), Some("Linux, Ubuntu 26.04 LTS"));
        assert_eq!(os_release("ID=x\n"), None);
        assert_eq!(os_release("PRETTY_NAME=\"\"\n"), None);
    }
}
