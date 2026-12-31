//! Camera commands: the cameras of this PC as inputs of a recording (CAM-4), the frames of a recorded camera and the view that
//! shows them (CAM-1, CAM-2).
//!
//! [CameraApi] is the `camera` area of the command API root (`sw_api`). A camera is a track of compressed packets, one a
//! frame, as eventfull stores them. What a frame shows is private: an agent asks once for each project to see it (CAM-3).
//! When frames came and which are missing, it reads without asking.
//!
//! What opens a camera, `ask_offers` and `preview` here and `capture.record` with the source of one, asks the person each time an
//! agent or a script calls it. No grant covers it.
#![cfg_attr(not(feature = "std"), no_std)]

mod inputs;

pub use inputs::{
    CAMERA_NAME_MAX, CAMERA_OFFERS_MAX, CAMERA_PATH, CAMERA_RATES_MAX, CAMERA_ROLE, CAMERA_WHY_MAX, CAMERAS_MAX, CameraCodec, CameraFormat,
    CameraInput, CameraInputs, CameraOffer, CameraSetUp, CameraSize, CameraState, is_camera,
};
#[cfg(feature = "std")]
pub use inputs::{CameraInputOwned, CameraInputsOwned, CameraOfferOwned};

#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{LookupError, SessionTime, SourceRef, TrackRef};
use sw_layouts_api::{OpenedWidget, WidgetPlace};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, IndexFrom1};

/// Longest text of an error, in bytes.
pub const CAMERA_TEXT_MAX: usize = 128;

/// Commands that read the frames of a camera and move from one to the next.
#[ww_trait(local = "Camera")]
pub trait CameraApi {
    /// What the camera `track` saw `at` a time, or at the playhead without one: the last frame that came before it, and
    /// the frames beside it. Its `frame` is `None` where none is: before the first, after the last, and in a gap, where the
    /// next frame is two frame times away or more.
    #[effect(read)]
    fn frame(track: TrackRef, at: Option<SessionTime>) -> Result<CameraMoment, CameraError<'i>>;

    /// Moves the playhead one frame of the camera `track` on or back, and answers with the frame it stands at. From a gap it
    /// goes to the frame at that end of the gap.
    #[effect(edit)]
    fn step(track: TrackRef, way: FrameStep) -> Result<CameraFrame, CameraError<'i>>;

    /// Moves the playhead to the start of the frame of the camera `track` it stands in, and shows it on the timeline. In a
    /// gap it stays and answers `NoFrameHere`.
    #[effect(edit)]
    fn jump(track: TrackRef) -> Result<CameraFrame, CameraError<'i>>;

    /// Opens the Camera view on the camera `track`: the frame at the playhead. Without a `place` an agent that runs in a tile
    /// gets it beside that tile, any other caller as a tab.
    #[effect(edit)]
    fn open(track: TrackRef, place: Option<WidgetPlace>) -> Result<OpenedWidget<'i>, CameraError<'i>>;

    /// Whether the pictures this caller takes of its project show the frames of cameras. An agent may not see them until the
    /// person allowed `see_frames`.
    #[effect(read)]
    fn sees_frames() -> Result<bool, CameraError<'i>>;

    /// Asks the person, once for each project, whether this agent may see the frames of the project's cameras. Until they
    /// say yes, a camera's lane and view are blank in every picture and film it takes, `capture.item` gives no payload of a
    /// frame, and no export, derived table, script or program gets the track. An agent on a cloud model sends what it sees to
    /// the maker of that model.
    #[effect(outbound)]
    fn see_frames() -> Result<(), CameraError<'i>>;

    /// The cameras of this PC: whether each can be opened now and else why not, its set-up, and how the one that is open
    /// stands. It opens none. `capture.record` with the source of a camera records it.
    #[effect(read)]
    fn inputs() -> Result<CameraInputs<'i>, CameraError<'i>>;

    /// Opens the camera `source` for a moment and answers with the sizes and rates it has; it takes no picture. The light of
    /// the camera may come on. The person is asked each time an agent calls this.
    #[effect(actuate)]
    fn ask_offers(source: SourceRef<'i>) -> Result<CameraInput<'i>, CameraError<'i>>;

    /// Opens the camera `source` and shows its newest frames in the Record panel, until `end_preview`. Nothing is saved, and
    /// this answers with no picture. The person is asked each time an agent calls this.
    #[effect(actuate)]
    fn preview(source: SourceRef<'i>) -> Result<CameraInput<'i>, CameraError<'i>>;

    /// Ends the preview of the camera `source`, and closes the camera unless it records.
    #[effect(edit)]
    fn end_preview(source: SourceRef<'i>) -> Result<(), CameraError<'i>>;

    /// Closes the camera `source`: its preview ends, and so does its recording. The other sources go on.
    #[effect(edit)]
    fn close(source: SourceRef<'i>) -> Result<(), CameraError<'i>>;

    /// Chooses the size, the rate and the exposure of the camera `source`. It opens nothing: the choice counts from the next
    /// time the camera opens.
    #[effect(edit)]
    fn set_up(source: SourceRef<'i>, set_up: CameraSetUp) -> Result<(), CameraError<'i>>;
}

/// Which way a step goes.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum FrameStep {
    /// To the frame before.
    Back,
    /// To the next frame.
    Forward,
}

/// What a camera saw at a time.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct CameraMoment {
    /// The time asked about.
    pub at: SessionTime,
    /// The frame that was on then; `None` where no frame is.
    pub frame: Option<CameraFrame>,
    /// When the frame before it began; before the gap, where no frame is.
    pub before: Option<SessionTime>,
    /// When the next frame began.
    pub after: Option<SessionTime>,
}

/// A frame of a camera.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct CameraFrame {
    /// Its number in the recording, from 1, in the order shown.
    pub number: IndexFrom1<Item, u64>,
    /// When it came. The light was seen earlier by the camera's delay, which nobody measured.
    pub start: SessionTime,
    /// Until when it was on: the next frame, or one frame time after its start where a gap follows.
    pub end: SessionTime,
    /// It can be decoded without the frames before it.
    pub is_key: bool,
    /// How large it is as compressed.
    pub size: Bytes<u64>,
    /// How wide its picture is, in pixels; `None` where the recording does not say.
    pub width: Option<u32>,
    /// How high its picture is, in pixels; `None` where the recording does not say.
    pub height: Option<u32>,
}

/// Why a camera command did nothing.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum CameraError<'i> {
    /// The track is not there.
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// The track holds no frames of a camera.
    NotACamera,
    /// No time was given and the timeline has no playhead.
    NoPlayhead,
    /// The playhead stands where the camera has no frame.
    NoFrameHere,
    /// No frame is further that way.
    NoFrameFurther,
    /// The person does not follow this agent, so the playhead stays.
    NotFollowed,
    /// The view did not open.
    NotOpened {
        /// Why.
        why: MaxLen<&'i str, CAMERA_TEXT_MAX>,
    },
    /// No camera has that source.
    NoSuchCamera,
    /// The camera cannot be opened, or not as asked.
    Refused {
        /// Why, and what to do.
        why: MaxLen<&'i str, CAMERA_WHY_MAX>,
    },
}
ww_api::api_error!(CameraError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(CameraErrorOwned);

#[cfg(feature = "std")]
impl core::fmt::Display for CameraErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Lookup { lookup } => lookup.fmt(f),
            Self::NotACamera => f.write_str("the track holds no frames of a camera"),
            Self::NoPlayhead => f.write_str("the timeline has no playhead: give a time"),
            Self::NoFrameHere => f.write_str("no frame here: the camera has none at the playhead"),
            Self::NoFrameFurther => f.write_str("the camera has no frame further that way"),
            Self::NotFollowed => f.write_str("the person does not follow this agent, so the playhead stays"),
            Self::NotOpened { why } => write!(f, "the view did not open: {}", why.as_str()),
            Self::NoSuchCamera => f.write_str("no camera has that source: camera.inputs lists them"),
            Self::Refused { why } => f.write_str(why.as_str()),
            Self::Unknown(_) => f.write_str("no frame, for a reason this program does not know"),
        }
    }
}

/// `Camera`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::CameraApi, local_trait = "Camera");
}
#[cfg(feature = "local")]
pub use local::{Camera, CameraDyn};
