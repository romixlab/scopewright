//! How a project is shared by link, and how much its guests may take (SHR-1, SHR-2).

use crate::Bytes;
use core::num::NonZeroUsize;
use exact_units::Secs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a project is shared by link, and how much the guests of its link may take.
///
/// The section is used whole or not at all: with a key or a value this version does not know it is held, and the app then
/// shares nothing and opens no link, as a relay or a limit the person chose would be left out else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShareSettings {
    /// Which relay the two PCs meet at when they do not reach each other directly: `"public"`, the free one of the iroh
    /// project (the default); `"off"`, none, so only PCs of one network meet; or `{ url = "https://..." }`, one of your own.
    /// A relay sees the IP addresses of both PCs, their one-time keys, how much is sent and when, and never what.
    pub relay: ShareRelay,
    /// How long a new link lives unless you choose otherwise: `{ secs = 14400 }`, 4 h (the default), any other time, or
    /// `"until_ended"`.
    pub life: ShareLife,
    /// Whether a new link goes on when its project is closed and when the app starts again, unless you choose otherwise.
    /// Off, it ends with either.
    pub keep: bool,
    /// Most guests let in to one link at once.
    pub guests_max: NonZeroUsize,
    /// Most guests of one link that wait for your yes at once; those after them are turned away.
    pub asking_max: NonZeroUsize,
    /// Most connections to one link at once that have not proven its secret yet.
    pub unproven_max: NonZeroUsize,
    /// Seconds a connection has to prove the link's secret; 0 counts as 1.
    #[schemars(with = "u32")]
    pub proof_wait: Secs<u32>,
    /// Most requests of one guest that run at once.
    pub requests_max: NonZeroUsize,
    /// Most ranges of a file that one request may ask for.
    pub ranges_max: NonZeroUsize,
    /// Most bytes in one answer to a guest, at most 255 KiB; less than 64 KiB counts as 64 KiB.
    #[schemars(with = "u64")]
    pub answer_max: Bytes,
    /// How fast this PC sends to all guests together: `"half"` of the upload it measures (the default), so your own calls go on, or
    /// `{ bytes_per_second = 1000000 }`.
    pub upload: ShareUpload,
    /// Longest name a guest may give itself, in characters.
    pub name_max: NonZeroUsize,
    /// Most bytes on this PC's disk that the project of a link you open may take while it is open; the parts used longest
    /// ago go first.
    #[schemars(with = "u64")]
    pub cache_max: Bytes,
    /// Whether the pointers and the selections of the others show on your timeline while a project is shared.
    pub show_cursors: bool,
    /// Whether the others see where you point, what you select and what time you look at while a project is shared.
    pub send_cursor: bool,
}

impl Default for ShareSettings {
    fn default() -> Self {
        let count = |count| NonZeroUsize::new(count).expect("not zero");
        Self {
            relay: ShareRelay::Public,
            life: ShareLife::Secs(Secs::new(4 * 60 * 60)),
            keep: false,
            guests_max: count(8),
            asking_max: count(8),
            unproven_max: count(16),
            proof_wait: Secs::new(10),
            requests_max: count(16),
            ranges_max: count(1024),
            answer_max: Bytes::new(255 << 10),
            upload: ShareUpload::Half,
            name_max: count(32),
            cache_max: Bytes::new(2 << 30),
            show_cursors: true,
            send_cursor: true,
        }
    }
}

/// Which relay two PCs meet at.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShareRelay {
    /// The free public relays of the iroh project.
    #[default]
    Public,
    /// None: only PCs that reach each other directly meet.
    Off,
    /// The relay at this address.
    Url(String),
}

/// How long a link lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShareLife {
    /// This many seconds.
    Secs(#[schemars(with = "u32")] Secs<u32>),
    /// Until the person ends it.
    UntilEnded,
}

/// How fast the guests of all links together are sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShareUpload {
    /// Half of the upload this PC measures.
    #[default]
    Half,
    /// This many bytes in a second.
    BytesPerSecond(#[schemars(with = "u64")] Bytes),
}
