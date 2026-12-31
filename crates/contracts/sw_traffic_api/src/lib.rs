//! Live traffic commands: the packets of the network cards and USB buses of this PC, recorded as they come (NET-8).
//!
//! [TrafficApi] is the `traffic` area of the command API root (`sw_api`). The app opens what is captured, by a helper with
//! rights of its own, and a module program makes packets of it: tracks as a capture file gives. `capture.stop` ends a capture
//! with the recording it is part of, or alone by the source that the start answers with.
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{SourceRef, TapeRun};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Longest text of an answer, in bytes.
pub const TRAFFIC_TEXT_MAX: usize = 512;
/// Longest name of a source or a program, in bytes.
pub const TRAFFIC_NAME_MAX: usize = 128;
/// Most sources of an answer.
pub const TRAFFIC_LISTED_MAX: usize = 512;
/// Most sources of one capture.
pub const TRAFFIC_SOURCES_MAX: usize = 16;
/// Most programs of an answer.
pub const TRAFFIC_PROGRAMS_MAX: usize = 32;
/// Longest settings of a program, in bytes of JSON.
pub const TRAFFIC_SETTINGS_MAX: usize = 16_384;

/// Commands that list what this PC can capture and start a capture.
#[ww_trait(local = "Traffic")]
pub trait TrafficApi {
    /// The network cards and USB buses of this PC, whether each can be captured now and else why not, the programs that make
    /// packets of them, and the capture that runs. It opens nothing.
    #[effect(read)]
    fn sources() -> Result<TrafficSources<'i>, TrafficError<'i>>;

    /// Records the packets of `spec` onto the current tape until `capture.stop`: it starts a recording, or joins the one that
    /// runs. The packets hold what people and programs send, passwords without encryption included. So the person is asked each
    /// time an agent calls this, and the system may ask for an administrator's password too. It answers before that: `sources`
    /// tells how the capture stands.
    #[effect(actuate)]
    fn record(spec: TrafficSpec<'i>) -> Result<TrafficStarted<'i>, TrafficError<'i>>;
}

/// What is captured.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficSpec<'i> {
    /// The sources by their `id` in the list: 1 or more.
    pub sources: MaxLen<RefVec<'i, MaxLen<&'i str, TRAFFIC_NAME_MAX>>, TRAFFIC_SOURCES_MAX>,
    /// Takes the packets for other PCs too, as far as they reach a card (promiscuous mode).
    pub others: bool,
    /// The program that makes packets of it, by its `id` in the list; the first one without.
    pub program: Option<MaxLen<&'i str, TRAFFIC_NAME_MAX>>,
    /// Settings of the program, a JSON object by group and field, over its defaults. What is captured is not among them.
    pub settings: Option<MaxLen<&'i str, TRAFFIC_SETTINGS_MAX>>,
}

/// What this PC can capture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficSources<'i> {
    /// How a capture gets its rights here.
    pub way: TrafficWay,
    /// What that means for the person and for other programs, and what to do where a capture can't start.
    pub about: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    /// The sources, network cards first.
    pub sources: MaxLen<RefVec<'i, TrafficSource<'i>>, TRAFFIC_LISTED_MAX>,
    /// Why the list is empty or not whole.
    pub note: Option<MaxLen<&'i str, TRAFFIC_TEXT_MAX>>,
    /// The programs in use that make packets of a capture. Without one nothing is captured.
    pub programs: MaxLen<RefVec<'i, TrafficProgram<'i>>, TRAFFIC_PROGRAMS_MAX>,
    /// The capture that runs in the caller's project.
    pub running: Option<TrafficRun<'i>>,
    /// Why the last capture of this project ended by itself.
    pub ended: Option<MaxLen<&'i str, TRAFFIC_TEXT_MAX>>,
}

/// How a capture gets its rights.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TrafficWay {
    /// The system asks for an administrator's password at each start.
    Asks,
    /// The members of a group capture without a question, and this user is one.
    Group,
    /// The same, but this user is not a member.
    NotInGroup,
    /// The helper is not installed.
    NotInstalled,
}

/// A network card or a USB bus.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficSource<'i> {
    /// Its name in a spec, `eth0` or `usb:1`.
    pub id: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// Its name as the system has it.
    pub name: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// What it is.
    pub about: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// What its packets begin with, such as Ethernet; `None` for a kind that can't be read.
    pub link: Option<MaxLen<&'i str, TRAFFIC_NAME_MAX>>,
    /// Whether it is on. A capture of one that is off begins, and packets come once it is on.
    pub is_up: bool,
    /// Why it can't be captured now, and what to do.
    pub refused: Option<MaxLen<&'i str, TRAFFIC_TEXT_MAX>>,
}

/// A program that makes packets of a capture. Its texts are its own words.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficProgram<'i> {
    /// Its id.
    pub id: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// Its name.
    pub label: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// Its version.
    pub version: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
    /// Why it asks for the traffic.
    pub reason: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    /// It can open connections, so what it reads may leave this PC.
    pub has_network: bool,
}

/// A capture that runs.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficRun<'i> {
    /// Its source in the recording, for `capture.stop`.
    pub source: SourceRef<'i>,
    /// The tape it goes to.
    pub at: TapeRun,
    /// What is captured, in words.
    pub what: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    /// Where it goes, in words.
    pub goes_to: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    /// Packets can come. Before, the program starts or the system asks for a password.
    pub is_open: bool,
    /// The items recorded: the packets, and one for each source.
    pub items: Count<Item, u64>,
    /// The packets that were lost.
    pub lost: Count<Item, u64>,
    /// More were lost, and nobody knows how many.
    pub is_loss_unknown: bool,
}

/// A capture that started.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficStarted<'i> {
    /// Its source in the recording, for `capture.stop`.
    pub source: SourceRef<'i>,
    /// The tape it goes to.
    pub at: TapeRun,
    /// What is captured, in words.
    pub what: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    /// Where it goes, in words.
    pub goes_to: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
}

/// Why a traffic command did nothing.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum TrafficError<'i> {
    /// A capture runs in this project already: stop it first.
    Running,
    /// No program is in use that makes packets of a capture, or not the one named.
    NoProgram,
    /// The source can't be captured now.
    Refused {
        /// Its name in the spec.
        source: MaxLen<&'i str, TRAFFIC_NAME_MAX>,
        /// Why, and what to do.
        why: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    },
    /// The sources or the settings can't be used.
    BadSpec {
        /// Why.
        why: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    },
    /// The capture did not start.
    NotStarted {
        /// Why.
        why: MaxLen<&'i str, TRAFFIC_TEXT_MAX>,
    },
}
ww_api::api_error!(TrafficError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(TrafficErrorOwned);

#[cfg(feature = "std")]
impl core::fmt::Display for TrafficErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Running => f.write_str("a capture runs in this project already: stop it first"),
            Self::NoProgram => f.write_str("no program in use makes packets of a capture: allow one on the Modules page of the settings"),
            Self::Refused { source, why } => write!(f, "{} can't be captured: {}", source.as_str(), why.as_str()),
            Self::BadSpec { why } => write!(f, "this can't be captured: {}", why.as_str()),
            Self::NotStarted { why } => write!(f, "the capture did not start: {}", why.as_str()),
            Self::Unknown(_) => f.write_str("no capture, for a reason this program does not know"),
        }
    }
}

/// `Traffic`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::TrafficApi, local_trait = "Traffic");
}
#[cfg(feature = "local")]
pub use local::{Traffic, TrafficDyn};
