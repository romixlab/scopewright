//! Devices found through the WireWeaver hub and directly: the list, labels, identity, firmware and board info,
//! connection state.
//!
//! - [HubPort]: how the session reaches the devices. `WwHub` lists them through wire_weaver's device list, the hub's
//!   and those of this PC, absent on the web, where [PageDevice] reaches the one device of the page; [NoDevices] finds none; with feature `test-support`, `FakeHub` is a hub
//!   in memory. A [SoundPort] adds the sound cards of this PC to any of them, or says why it lists none.
//! - [DemoPort]: any of them with the demo's pretend device beside, while a demo runs.
//! - [SharedStreams]: a device whose streams are opened once for all who read them.
//! - [slots_of]: the mount slots of an open device; [SlotModule]: one as the session mounts it, the API loaded in it
//!   known only at run time (DEV-40).
//! - [device_streams]: the streams an open device serves, found by walking its API.
//! - [device_time]: the time of a device that serves a clock.
//! - [protection()]: what a device's API says of its outputs without a host; [Lifecycle]: what it did last to protect
//!   itself, who has its levels armed and what a person chose for them; [protected_levels()]: the levels a program can arm
//!   through `ww_arming::Arming`, or hold on older firmware, and [LevelNow]: who has one now (DEV-38).
//! - [Roles]: the session's roles, which device each is bound to, pins, and the project's labels of devices.

pub mod beside;
mod client;
mod clock;
mod demo;
#[cfg(any(test, feature = "test-support"))]
mod fake;
mod kept;
mod levels;
mod lifecycle;
mod lock;
mod mismatch;
mod none;
mod page;
mod port;
mod protection;
mod readings;
mod roles;
mod shared;
mod slots;
mod sound;
mod streams;
mod wakers;
#[cfg(not(target_arch = "wasm32"))]
mod ww_hub;

pub use clock::{ClockError, device_time};
pub use demo::{DemoDevice, DemoMaker, DemoPlug, DemoPort};
#[cfg(any(test, feature = "test-support"))]
pub use fake::FakeHub;
pub use kept::{KEPT_INPUTS_MAX, KeptInput, KeptInputs, KeptInputsError};
pub use levels::{ARMED_MAX, Holder, LevelNow, NotRead, PROTECTED_MAX, ProtectedLevel, SafeOutput, Way};
pub use lifecycle::{
    Ages, End, LAST_ACTION, LEVELS, LastWords, LevelChange, Lifecycle, OPEN_HOLDS, TimeTextError, Went, ago_words, choose, chooses_apart,
    forget_choices, last_words, level_name, lifecycle_item, time_from, time_in_force, time_text,
};
pub use none::NoDevices;
pub use page::{PageDevice, Spawn, UNKNOWN_PRODUCT};
pub use port::{
    ArmRefused, FirmwareMismatch, Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route, Serial, Sound, Sources,
};
pub use protection::{Protection, lifecycle_path, protected_levels, protection};
pub use readings::{InputReadings, ReadingClock, ReadingsError, Sent, StreamItem, StreamReadings, StreamTap, Told};
pub use roles::{Binding, Bound, LABELS_MAX, ROLES_MAX, Roles, RolesError, Wanted};
pub use shared::{SHARED_BYTES_MAX, SHARED_ITEMS_MAX, SharedStreams};
pub use slots::{SlotModule, request_built_for, slots_of};
pub use sound::{
    DefaultRate, SOUND_ENDPOINTS_MAX, SOUND_KEY_PREFIX, SessionNow, SoundError, SoundInput, SoundOpened, SoundPort, SoundStream, VoiceCard,
    VoiceOpened, VoiceSource, sharing,
};
pub use streams::{
    Blocked, DEPTH_MAX, DeviceStream, DeviceStreams, ELEMENTS_MAX, ElementKey, Feed, GAPS_MAX, Gap, LEVELS_MAX, PATH_MAX, PROPERTIES_MAX,
    STREAMS_MAX, StreamsError, device_streams, item_type_at, readings_at, stream_at,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ww_hub::{ArmEnd, ArmLost, ArmedLevel, HubAt, LanStart, LevelArming, OwnValue, OwnValues, WwHub};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_settings as _;
