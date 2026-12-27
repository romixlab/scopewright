//! How the app looks for a newer release, downloads it and keeps the releases before it (PLAT-48).

use crate::Bytes;
use core::num::NonZeroUsize;
use exact_units::{Hours, Secs};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the app looks for a newer release. Every check runs in the background: a slow link or a hanging server never
/// delays the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdatesSettings {
    /// What the app does about a newer release: `"download"` it and offer a restart (the default), `"notify"` and
    /// download on a click, or `"off"`, which checks nothing unasked and refuses a check.
    pub mode: UpdatesMode,
    /// Which releases the app offers: `"stable"` (the default); `"beta"`, the newer of the latest beta and the latest
    /// stable release; or `"nightly"`, each night's newest work, which nobody has tried yet and which may break.
    pub channel: UpdatesChannel,
    /// Hours between checks, after the first one at the start; 0 counts as 1.
    #[schemars(with = "u16")]
    #[serde(rename = "check_interval_hours")]
    pub check_interval: Hours<u16>,
    /// Releases kept besides the installed, the running and the last good one; the bar's menu switches back to any
    /// kept release.
    pub keep_releases: NonZeroUsize,
    /// Largest download of a release, in bytes; a bigger one is refused. Less than 1 MiB counts as 1 MiB.
    #[schemars(with = "u64")]
    pub download_max: Bytes,
    /// Seconds after the start before the first check, so the start itself stays quick.
    #[schemars(with = "u32")]
    pub start_delay: Secs<u32>,
    /// Seconds a connection to the release server may take before the check gives up.
    #[schemars(with = "u32")]
    pub connect_timeout: Secs<u32>,
    /// Seconds the whole manifest may take to arrive before the check gives up.
    #[schemars(with = "u32")]
    pub manifest_timeout: Secs<u32>,
    /// Seconds a download may go without a byte before it gives up.
    #[schemars(with = "u32")]
    pub stall_timeout: Secs<u32>,
}

impl Default for UpdatesSettings {
    fn default() -> Self {
        Self {
            mode: UpdatesMode::Download,
            channel: UpdatesChannel::Stable,
            check_interval: Hours::new(24),
            keep_releases: NonZeroUsize::new(3).expect("not zero"),
            download_max: Bytes::new(512 << 20),
            start_delay: Secs::new(30),
            connect_timeout: Secs::new(10),
            manifest_timeout: Secs::new(30),
            stall_timeout: Secs::new(30),
        }
    }
}

/// What the app does about a newer release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UpdatesMode {
    /// Checks, downloads and checks the signature, then offers a restart.
    #[default]
    Download,
    /// Checks and shows a newer release; it downloads on a click.
    Notify,
    /// Checks nothing unasked, and refuses a check.
    Off,
}

/// Which releases the app offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UpdatesChannel {
    /// Stable releases only.
    #[default]
    Stable,
    /// The newer of the latest beta and the latest stable release.
    Beta,
    /// Each night's newest work, which nobody has tried yet and which may break. Only a build with the nightly key has
    /// this channel.
    Nightly,
}
