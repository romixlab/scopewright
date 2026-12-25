//! Where the badge's update view comes from: vhrd_egui's `ve_self_update` on its own thread, made from this build and
//! the `[updates]` settings.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;

use exact_units::{Mebibytes, Rounding};
use sw_settings::{UpdatesChannel, UpdatesMode, UpdatesSettings};
use ve_launch::Launched;
use ve_release::manifest::{Channel, KeyError, Keys};
use ve_self_update::{Config, Hours, Mib, Mode, Secs, SelfManaged, Settings};
use ve_update::{Relaunch, Releases, Watcher};

/// Where the release manifests are: `MANIFESTS_URL/CHANNEL.json` and its signature.
pub const MANIFESTS_URL: &str = "https://github.com/romixlab/scopewright/releases/download/manifest";

/// The words of a distribution's package in place of updates, given to its build: such a build never checks.
const PACKAGED: Option<&str> = option_env!("SW_UPDATE_EXPLANATION");

/// The badge's update source: the view it draws and the commands it sends, and what the app tells the updater.
pub trait UpdateSource: Releases + Send + Sync {
    /// Ends the running release's trial: its window has drawn.
    fn mark_good(&self) {}

    /// Takes changed `[updates]` settings.
    fn set_settings(&self, _settings: &UpdatesSettings) {}
}

impl UpdateSource for SelfManaged {
    fn mark_good(&self) {
        Self::mark_good(self);
    }

    fn set_settings(&self, settings: &UpdatesSettings) {
        Self::set_settings(self, settings_of(settings));
    }
}

/// The release and backup keys of `texts`, each the base64 line of a `minisign.pub` file or the whole file; `None`
/// for a build without them.
///
/// # Errors
///
/// A key that does not decode, or two equal keys.
pub fn keys(texts: Option<(&str, &str)>) -> Result<Option<Keys>, KeyError> {
    texts.map(|(release, backup)| Keys::new(release, backup)).transpose()
}

/// The updater's config for the program `exe` with `keys`; `launcher` is what a restart starts, the installed
/// release's program when `None`.
pub fn config(exe: PathBuf, keys: Option<Keys>, launcher: Option<PathBuf>) -> Config {
    Config {
        app: crate::names::APP_ID.to_owned(),
        program: sw_launch::LAUNCHER.program.to_owned(),
        exe,
        manifests_url: MANIFESTS_URL.to_owned(),
        keys,
        target: ve_self_update::TARGET.to_owned(),
        launcher,
        launcher_file: Some(sw_launch::LAUNCHER_FILE.to_owned()),
        unpack: ve_release::unpack::Limits::default(),
        packaged: PACKAGED.map(str::to_owned),
        #[cfg(target_os = "linux")]
        place: ve_release::install::Home::from_env().map(place),
    }
}

/// The install's names on Linux: the launcher on `PATH`, and the desktop entry and icon a release package carries
/// (`.github/workflows/release.yml`); what an update and `scopewright self` place.
#[cfg(target_os = "linux")]
pub const LINUX_INSTALL: ve_release::install::App<'static> = ve_release::install::App {
    name: sw_launch::LAUNCHER.name,
    program: sw_launch::LAUNCHER.program,
    launcher: sw_launch::LAUNCHER_FILE,
    desktop: "scopewright.desktop",
    icon: Some("scopewright.svg"),
    desktop_id: crate::names::APP_ID,
};

/// The files an update places in `home`: those of [`LINUX_INSTALL`].
#[cfg(target_os = "linux")]
pub fn place(home: ve_release::install::Home) -> ve_self_update::Place {
    let app = LINUX_INSTALL;
    ve_self_update::Place {
        home,
        name: app.name.to_owned(),
        launcher: app.launcher.to_owned(),
        desktop: app.desktop.to_owned(),
        icon: app.icon.map(str::to_owned),
        desktop_id: app.desktop_id.to_owned(),
        program: app.program.to_owned(),
    }
}

/// The updater's settings from the `[updates]` settings.
pub fn settings_of(settings: &UpdatesSettings) -> Settings {
    let hours = NonZeroU32::new(u32::from(settings.check_interval.get())).unwrap_or(NonZeroU32::MIN);
    let download_max: Mebibytes<u32> = settings.download_max.to_saturating(Rounding::Floor);
    Settings {
        mode: match settings.mode {
            UpdatesMode::Download => Mode::Download,
            UpdatesMode::Notify => Mode::Notify,
            UpdatesMode::Off => Mode::Off,
        },
        channel: match settings.channel {
            UpdatesChannel::Stable => Channel::Stable,
            UpdatesChannel::Beta => Channel::Beta,
        },
        check_interval: Hours(hours),
        keep_releases: settings.keep_releases.get(),
        download_max: Mib(NonZeroU32::new(download_max.get()).unwrap_or(NonZeroU32::MIN)),
        start_delay: Secs(settings.start_delay.get()),
        connect_timeout: Secs(settings.connect_timeout.get()),
        manifest_timeout: Secs(settings.manifest_timeout.get()),
        stall_timeout: Secs(settings.stall_timeout.get()),
        // how often a broken download is tried again: the library's own numbers
        ..Settings::default()
    }
}

/// What the launcher told this process: `None` for a start without one, and then the reason when its variables do
/// not read.
pub fn launched() -> (Option<Launched>, Option<String>) {
    match Launched::from_env() {
        Ok(launched) => (launched, None),
        Err(error) => (None, Some(format!("A restart starts the release itself, not the launcher: {error}"))),
    }
}

/// How the bar's Restart starts the installed release in a process `launched`: under a watching launcher it exits
/// for the launcher to start it, else it starts the launcher (or the release) itself.
pub fn relaunch(launched: Option<&Launched>) -> Relaunch {
    let watcher = launched.and_then(|l| Some(Watcher { pid: l.watcher?, code: l.restart_code()? }));
    watcher.map_or_else(Relaunch::new, Relaunch::watched)
}

/// Starts the updater of this process, `launched` by a launcher or not, with `settings`, the build's release and
/// backup key lines `keys` (see [`keys`]) and a repaint of `ctx` after each change; with a warning when the keys do
/// not read, then without them.
///
/// # Errors
///
/// The program this process runs is unknown.
pub fn start(
    ctx: &egui::Context,
    settings: &UpdatesSettings,
    launched: Option<&Launched>,
    keys: Option<(&str, &str)>,
) -> std::io::Result<(Arc<SelfManaged>, Vec<String>)> {
    let exe = std::env::current_exe()?;
    let mut warnings = Vec::new();
    let keys = self::keys(keys).unwrap_or_else(|error| {
        warnings.push(format!("Updates are not checked: the build's release keys do not read: {error}"));
        None
    });
    let config = config(exe, keys, launched.map(|l| l.launcher.clone()));
    let ctx = ctx.clone();
    let source = SelfManaged::start(config, settings_of(settings), move || ctx.request_repaint());
    Ok((Arc::new(source), warnings))
}
