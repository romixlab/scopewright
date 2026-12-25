//! What the app is called, on the screen and to the system.

/// Window class and storage id. Matches `StartupWMClass` in `deploy/scopewright.desktop`, so the taskbar
/// shows the right icon, and names the folder eframe keeps `app.ron` in.
pub const APP_ID: &str = "scopewright";

/// The Windows AppUserModelID of the window and of the Start menu entry the installer makes
/// (`deploy/scopewright.iss`), so the taskbar groups and pins the window under that entry and not under the
/// release's own program, whose path changes with every release.
pub const APP_USER_MODEL_ID: &str = "VHRD.Scopewright";

/// Name shown in the title bar and the launcher.
pub const DISPLAY_NAME: &str = "Scopewright";

/// The version, commit and time of this build, for `--version` and the top bar's badge.
#[must_use]
pub fn build_info() -> ve_basics::BuildInfo {
    ve_basics::build_info!()
}
