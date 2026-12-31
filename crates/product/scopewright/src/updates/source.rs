//! Where the badge's update view comes from: vhrd_egui's `ve_self_update` on its own thread, made from this build and
//! the `[updates]` settings.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;

use crate::settings::UPDATE_CHANNEL;
use exact_units::{Mebibytes, Rounding};
use sw_settings::{UpdatesChannel, UpdatesMode, UpdatesSettings};
use vc_settings::{Layer, Problem, ProblemKind};
use ve_launch::Launched;
use ve_release::manifest::{Channel, KeyError, Keys};
use ve_self_update::{ChannelFrom, Config, Hours, Mib, Mode, OnAttached, Secs, SelfManaged, Settings};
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
    fn set_settings(&self, _settings: &UpdatesRead) {}
}

impl UpdateSource for SelfManaged {
    fn mark_good(&self) {
        Self::mark_good(self);
    }

    fn set_settings(&self, settings: &UpdatesRead) {
        Self::set_settings(self, settings_of(settings));
    }
}

/// The `[updates]` settings as the app read them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdatesRead {
    /// The values in use.
    pub settings: UpdatesSettings,
    /// What names the channel: only a file that reads is somebody's choice to leave nightly.
    pub channel_from: ChannelFrom,
}

impl UpdatesRead {
    /// The settings of `layered`. The channel counts as unread when the person's or the machine's file does not read,
    /// its own value is wrong, or nothing names it while something else in the settings is wrong, such as a misspelled
    /// key. Without a line in a file that reads it comes from elsewhere: a file that is gone or empty chooses nothing.
    #[must_use]
    pub fn of(layered: &ve_settings::Layered<sw_settings::Settings>) -> Self {
        // a project cannot set these, so its file says nothing about them
        let mut problems = layered.problems().iter().filter(|p| p.origin.layer != Layer::Project).peekable();
        let named_by = layered
            .entries()
            .iter()
            .find(|e| e.key == UPDATE_CHANNEL)
            .map_or(Layer::Default, |e| e.origin.layer);
        let unnamed = named_by == Layer::Default && problems.peek().is_some();
        let is_bad = |p: &Problem| {
            p.kind == ProblemKind::Unreadable
                || (p.kind == ProblemKind::BadValue && [UPDATE_CHANNEL, "updates", ""].contains(&p.key.as_str()))
        };
        Self {
            settings: layered.settings().updates,
            channel_from: match named_by {
                _ if unnamed || problems.any(is_bad) => ChannelFrom::Unread,
                Layer::System | Layer::User => ChannelFrom::File,
                Layer::Default | Layer::Project | Layer::Env | Layer::Flags => ChannelFrom::Elsewhere,
            },
        }
    }
}

/// The public keys a build embeds, each the base64 line of a `minisign.pub` file or the whole file.
#[derive(Debug, Clone, Copy)]
pub struct KeyTexts<'a> {
    /// The key of every stable and beta release.
    pub release: &'a str,
    /// The offline key in place of a lost release key.
    pub backup: &'a str,
    /// The key of the nightlies, which counts for them alone; without it the build has no nightly channel.
    pub nightly: Option<&'a str>,
}

/// The keys of `texts`; `None` for a build without them.
///
/// # Errors
///
/// A key that does not decode, or two equal keys.
pub fn keys(texts: Option<KeyTexts<'_>>) -> Result<Option<Keys>, KeyError> {
    let Some(KeyTexts { release, backup, nightly }) = texts else {
        return Ok(None);
    };
    let keys = Keys::new(release, backup)?;
    nightly.map_or(Ok(keys.clone()), |nightly| keys.with_nightly(nightly)).map(Some)
}

/// The keys of `texts` for the updater, and what to tell the person of those that do not read. A bad nightly key costs
/// the nightly channel alone, a bad release or backup key every channel.
pub fn usable_keys(texts: Option<KeyTexts<'_>>) -> (Option<Keys>, Option<String>) {
    match keys(texts) {
        Ok(keys) => (keys, None),
        Err(error @ (KeyError::Nightly(_) | KeyError::NightlySame)) => {
            let others = keys(texts.map(|texts| KeyTexts { nightly: None, ..texts })).unwrap_or_default();
            (others, Some(format!("This build has no nightly channel: its key does not read: {error}")))
        }
        Err(error) => (None, Some(format!("Updates are not checked: the build's release keys do not read: {error}"))),
    }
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
        attached: None,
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
pub fn settings_of(read: &UpdatesRead) -> Settings {
    let settings = &read.settings;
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
            UpdatesChannel::Nightly => Channel::Nightly,
        },
        channel_from: read.channel_from,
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

/// Starts the updater of this process, `launched` by a launcher or not, with `settings`, the build's key
/// lines `keys` (see [`usable_keys`]) and a repaint of `ctx` after each change; with a warning when the keys do
/// not read, then without them. Each manifest a check accepts gives the texts it carries to `attached`.
///
/// # Errors
///
/// The program this process runs is unknown.
pub fn start(
    ctx: &egui::Context,
    settings: &UpdatesRead,
    launched: Option<&Launched>,
    (keys, attached): (Option<KeyTexts<'_>>, OnAttached),
) -> std::io::Result<(Arc<SelfManaged>, Vec<String>)> {
    let exe = std::env::current_exe()?;
    let (keys, warning) = usable_keys(keys);
    let config = Config {
        attached: Some(attached),
        ..config(exe, keys, launched.map(|l| l.launcher.clone()))
    };
    let ctx = ctx.clone();
    let source = SelfManaged::start(config, settings_of(settings), move || ctx.request_repaint());
    Ok((Arc::new(source), warning.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Layered, Sources};
    use vc_settings::Files;

    /// The updates' settings of a person whose file says `user`, in a project whose file says `project`.
    fn read(user: &str, project: &str) -> UpdatesRead {
        read_with(user, project, None)
    }

    /// As [`read`], with the channel in the variable `env`.
    fn read_with(user: &str, project: &str, env: Option<&str>) -> UpdatesRead {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, text).expect("a settings file");
            Some(path)
        };
        let files = Files {
            user: file("user.toml", user),
            project: file("project.toml", project),
            ..Files::default()
        };
        let tool = || sw_settings::tool("0.0.0");
        let var = |name: &str| env.filter(|_| name == "SCOPEWRIGHT_UPDATES_CHANNEL").map(Into::into);
        UpdatesRead::of(&Layered::load(tool(), Sources::new(&tool(), files, var, Vec::new())))
    }

    #[test]
    fn only_a_file_that_names_the_channel_is_the_persons_choice() {
        for (text, channel) in [
            ("[updates]\nchannel = \"stable\"\n", UpdatesChannel::Stable),
            ("[updates]\nchannel = \"nightly\"\n", UpdatesChannel::Nightly),
            // something else is wrong, and the channel is named all the same
            ("[updates]\nchannel = \"beta\"\nmoode = \"off\"\n", UpdatesChannel::Beta),
        ] {
            let read = read(text, "");
            assert_eq!((read.settings.channel, read.channel_from), (channel, ChannelFrom::File), "{text}");
            assert_eq!(settings_of(&read).channel_from, ChannelFrom::File);
        }
        // a file that is empty, says something else or is overruled; a project says nothing about updates
        for (user, project, env) in [
            ("", "", None),
            ("[updates]\nmode = \"notify\"\n", "", None),
            ("", "[broken", None),
            ("[updates]\nchannel = \"nightly\"\n", "", Some("beta")),
        ] {
            let read = read_with(user, project, env);
            assert_eq!(read.channel_from, ChannelFrom::Elsewhere, "{user}{project}");
            assert_eq!(settings_of(&read).channel_from, ChannelFrom::Elsewhere);
        }
    }

    #[test]
    fn a_channel_that_does_not_read_is_nobodys_choice() {
        for text in [
            "[updates]\nchannel = \"nightli\"\n",
            "[updates]\nchanel = \"nightly\"\n",
            "[update]\nchannel = \"nightly\"\n",
            "updates = \"nightly\"\n",
            "[updates]\nchannel = \"nightly\"\n[timeline]\nx = \"no end\n",
        ] {
            let read = read(text, "");
            assert_eq!(read.channel_from, ChannelFrom::Unread, "{text}");
            assert_eq!(settings_of(&read).channel_from, ChannelFrom::Unread, "{text}");
        }
    }
}
