//! The cameras this PC has now, as inputs of a recording (CAM-4): what each offers, how it is set up and how it stands.

use sw_api_types::SourceRef;
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Most cameras of an answer.
pub const CAMERAS_MAX: usize = 32;
/// Most sizes of a camera in an answer.
pub const CAMERA_OFFERS_MAX: usize = 64;
/// Most rates of one size in an answer.
pub const CAMERA_RATES_MAX: usize = 16;
/// Longest name of a camera, in bytes.
pub const CAMERA_NAME_MAX: usize = 128;
/// Longest reason or advice, in bytes.
pub const CAMERA_WHY_MAX: usize = 256;

/// The path of the source of every camera.
pub const CAMERA_PATH: &str = "camera";
/// What the role of the source of every camera starts with.
pub const CAMERA_ROLE: &str = "camera-";

/// Whether the source `path` of `role` is a camera of this PC. Everything that may open one, and everything that asks the person
/// before that, tells a camera by this.
pub fn is_camera(role: &str, path: &str) -> bool {
    path == CAMERA_PATH && role.starts_with(CAMERA_ROLE)
}

/// The cameras of this PC.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CameraInputs<'i> {
    /// Why no camera can be used here at all; `None` where they can.
    pub off: Option<MaxLen<&'i str, CAMERA_WHY_MAX>>,
    /// The cameras, those that record and are away among them.
    pub cameras: MaxLen<RefVec<'i, CameraInput<'i>>, CAMERAS_MAX>,
}

/// A camera as an input.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CameraInput<'i> {
    /// Its source, for `capture.record`, `capture.stop` and the commands here.
    pub source: SourceRef<'i>,
    /// Its name, as the system shows it.
    pub name: MaxLen<&'i str, CAMERA_NAME_MAX>,
    /// How it stands.
    pub state: CameraState,
    /// Its newest frames are shown in the Record panel.
    pub previews: bool,
    /// Why it cannot be opened now or closed by itself, and what to do.
    pub why: Option<MaxLen<&'i str, CAMERA_WHY_MAX>>,
    /// What it can send, the largest size first. Empty until it was opened once: asking a camera opens it.
    pub offers: MaxLen<RefVec<'i, CameraOffer<'i>>, CAMERA_OFFERS_MAX>,
    /// Whether the camera takes a fixed exposure; `None` until it was opened once.
    pub takes_exposure: Option<bool>,
    /// Whether the camera can be told to keep its rate in dim light; `None` until it was opened once.
    pub takes_rate_kept: Option<bool>,
    /// What the person chose for it.
    pub set_up: CameraSetUp,
    /// What it sends while it is open, else what it would be asked for; `None` until that is known.
    pub format: Option<CameraFormat>,
    /// The rate measured over its last frames, in thousandths of a frame a second; `None` while it is closed.
    pub rate_now: Option<u32>,
    /// It sends fewer frames than its format says, as the light is dim.
    pub is_dark: bool,
    /// What a second of it takes on the disk, measured when it was open last; `None` before that.
    pub second: Option<Bytes<u64>>,
    /// The frames of the recording that runs, or of the last one.
    pub frames: Count<Item, u64>,
    /// The frames of it that were lost, dropped or refused.
    pub lost: Count<Item, u64>,
    /// Frames were lost, and nobody knows how many.
    pub is_loss_unknown: bool,
}

/// How a camera stands.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum CameraState {
    /// Closed: it sees nothing.
    Closed,
    /// Open for a preview; nothing is saved.
    Open,
    /// It records.
    Recording,
    /// It records and is unplugged: it goes on once it is back.
    Waiting,
    /// Another program uses it.
    Busy,
    /// The system does not let this app use it.
    NoAccess,
    /// It is not plugged in.
    Absent,
}

/// A size a camera sends.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CameraOffer<'i> {
    /// How wide the picture is, in pixels.
    pub width: u32,
    /// How high the picture is, in pixels.
    pub height: u32,
    /// How the frames are coded.
    pub codec: CameraCodec,
    /// Its rates, the highest first, in thousandths of a frame a second.
    pub rates: MaxLen<RefVec<'i, u32>, CAMERA_RATES_MAX>,
}

/// How the frames of a camera are coded.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum CameraCodec {
    /// Each frame is a JPEG picture.
    Jpeg,
    /// H.264: most frames hold what changed.
    H264,
}

/// What a camera sends.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct CameraFormat {
    /// How wide the picture is, in pixels.
    pub width: u32,
    /// How high the picture is, in pixels.
    pub height: u32,
    /// How the frames are coded.
    pub codec: CameraCodec,
    /// Frames a second, in thousandths; 0 where the camera does not say.
    pub rate: u32,
}

/// What a person chose for a camera. It counts from the next time the camera opens.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default))]
pub struct CameraSetUp {
    /// The size; `None` takes 1920 x 1080, or the nearest the camera has.
    pub size: Option<CameraSize>,
    /// Frames a second, in thousandths; `None` takes 30, or the nearest the camera has.
    pub rate: Option<u32>,
    /// How long each picture collects light; `None` leaves it to the camera.
    pub exposure: Option<Nanos<u64>>,
    /// Keeps the frame rate in dim light: the picture gets darker instead.
    pub keeps_rate: bool,
}

/// The size of a picture.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct CameraSize {
    /// How wide it is, in pixels.
    pub width: u32,
    /// How high it is, in pixels.
    pub height: u32,
}
