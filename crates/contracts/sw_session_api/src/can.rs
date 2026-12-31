//! `session.can`: frames sent on a CAN bus, once or on a timer (CAN-7), and the DBC files that name its signals (CAN-6).
//!
//! A bus is named as `session.sources` names what its device serves, without the stream: `can[0]`. None of these commands
//! changes the bit rate or the mode of a bus.

use crate::{Attached, SessionError};
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{ActorId, DataPath, SourceRef};
use ww_api::prelude::*;
#[cfg(feature = "std")]
use ww_can_bus::FrameOwned;
use ww_can_bus::{CanId, Frame};
use ww_si::units::{Item, Line};
use ww_si::{Count, Index, IndexFrom1, Millis};

/// Shortest time between two sends of a frame on a timer.
pub const CAN_EVERY_MIN: Millis<u32> = Millis::new(1);
/// Longest time between two sends of a frame on a timer.
pub const CAN_EVERY_MAX: Millis<u32> = Millis::new(3_600_000);
/// Most frames on a timer on one bus.
pub const CAN_TIMERS_MAX: usize = 32;
/// Most frames on a timer in the app.
pub const CAN_TIMERS_LISTED_MAX: usize = 128;
/// Most signals of a DBC file shown as lanes by one decoder.
pub const DBC_LANES_MAX: usize = 64;
/// Longest name of a signal with its message, `Engine.Speed`, in bytes.
pub const DBC_LANE_NAME_MAX: usize = 257;
/// Longest name of a unit as a DBC file writes it, in bytes.
pub const DBC_UNIT_MAX: usize = 32;
/// Most signals one page of [CanApi::dbc] holds.
pub const DBC_PAGE_MAX: usize = 100;
/// Most mistakes of a file one page of [CanApi::dbc] holds.
pub const DBC_FAULTS_MAX: usize = 20;
/// Longest text of a mistake in a file, in bytes.
pub const DBC_FAULT_MAX: usize = 256;

/// The number of a frame on a timer, never given twice while the app runs.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord))]
pub struct CanTimerId(pub u32);

/// The CAN buses of the devices the caller's session has.
#[ww_trait(local = "Can")]
pub trait CanApi {
    /// Sends `frame` once on the CAN bus `bus`, such as `can[0]`. The answer says that the device took it into its queue,
    /// not that another node acknowledged it. Refused for a frame that the bus cannot carry: more than 8 bytes that is no
    /// CAN FD frame, a remote frame with bytes, a length CAN FD does not have.
    #[effect(outbound)]
    fn send(bus: SourceRef<'i>, frame: Frame<'i>) -> Result<(), SessionError>;

    /// Sends `frame` on `bus` at once and then again every `every`, from [CAN_EVERY_MIN] to [CAN_EVERY_MAX], at most
    /// [CAN_TIMERS_MAX] on one bus. The app keeps the time, so the time between two frames varies by some milliseconds.
    /// It ends with `stop_sending`, and by itself when its caller leaves (a script's run ends, an agent disconnects, the
    /// app quits), its project closes or its device goes; it never starts again by itself.
    #[effect(outbound)]
    fn send_every(bus: SourceRef<'i>, frame: Frame<'i>, every: Millis<u32>) -> Result<CanTimerId, SessionError>;

    /// Stops the frame on the timer `timer`, whoever started it. Refused with [SessionError::UnknownJob] for one that
    /// ended.
    #[effect(edit)]
    fn stop_sending(timer: CanTimerId) -> Result<(), SessionError>;

    /// The frames on a timer in the caller's project, the oldest first.
    #[effect(read)]
    fn sending() -> Result<MaxLen<RefVec<'i, CanTimer<'i>>, CAN_TIMERS_LISTED_MAX>, SessionError>;

    /// What the DBC file `file` of the project says, its signals from the one numbered `from` on. `data.put_file` puts a
    /// file into the project; the usual place is `files/can/`.
    #[effect(read)]
    fn dbc(file: DataPath<'i>, from: Option<Index<Item, u32>>) -> Result<DbcPage<'i>, SessionError>;

    /// Decodes the frames of the source `frames`, such as `can[0].rx`, with the DBC file `file` of the project: an item
    /// per frame with all its signals, and a lane for each of `lanes`, named as `dbc` tells them. It is a decoder like
    /// those of `session.sources.attach_decoder` and is detached with `session.sources.detach_decoder`. Later changes of
    /// the file do not reach it. Attached again to the same source, the same file changes the decoder there: it keeps its
    /// number, takes the file and the lanes as they are now, and decodes again when they differ. No job is named then.
    #[effect(edit, job)]
    fn attach_dbc(
        frames: SourceRef<'i>,
        file: DataPath<'i>,
        lanes: MaxLen<RefVec<'i, MaxLen<&'i str, DBC_LANE_NAME_MAX>>, DBC_LANES_MAX>,
    ) -> Result<Attached, SessionError>;
}

/// A frame sent on a timer.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CanTimer<'i> {
    /// Its number, for `stop_sending`.
    pub id: CanTimerId,
    /// The bus it is sent on.
    pub bus: SourceRef<'i>,
    /// What is sent.
    pub frame: Frame<'i>,
    /// The time between two sends.
    pub every: Millis<u32>,
    /// Who started it.
    pub by: ActorId,
    /// How often the device took it.
    pub sent: Count<Item, u64>,
    /// How often it was not sent: the device's queue was full, or the time was over before the last send ended.
    pub missed: Count<Item, u64>,
}

/// A part of what a DBC file says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct DbcPage<'i> {
    /// How many messages the file has, those without signals too.
    pub messages: Count<Item, u32>,
    /// The signals of this page, by the identifier of their message.
    pub signals: MaxLen<RefVec<'i, DbcSignal<'i>>, DBC_PAGE_MAX>,
    /// The number of the first signal of the next page; `None` after the last.
    pub next: Option<Index<Item, u32>>,
    /// The first mistakes of the file. What they stand in is left out, the rest of the file holds.
    pub faults: MaxLen<RefVec<'i, DbcFault<'i>>, DBC_FAULTS_MAX>,
    /// How many mistakes there are.
    pub faulty: Count<Item, u32>,
}

/// A signal as a DBC file describes it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct DbcSignal<'i> {
    /// The identifier of its message.
    pub message: CanId,
    /// Its name with that of its message, `Engine.Speed`: what `attach_dbc` takes as a lane.
    pub name: MaxLen<&'i str, DBC_LANE_NAME_MAX>,
    /// The unit as the file writes it; empty for none.
    pub unit: MaxLen<&'i str, DBC_UNIT_MAX>,
    /// Whether the file names its values, so its lane shows states instead of a curve.
    pub has_names: bool,
}

/// A mistake in a DBC file.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DbcFault<'i> {
    /// Its line.
    pub line: IndexFrom1<Line, u32>,
    /// What is wrong, in words.
    pub why: MaxLen<&'i str, DBC_FAULT_MAX>,
}

/// `Can`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Can, CanDyn};
