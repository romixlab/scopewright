//! Recorded cameras (CAM-1): the frames of a packet track, read without decoding one.
//!
//! [moment] tells which frame a camera had at a time and which are beside it, and that it had none in a gap. [is_camera] and
//! [is_camera_lane] tell a camera's track from the others. The picture of a frame comes through [Pictures].

mod describe;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
mod frames;
mod picture;
mod track;

pub use frames::{Frames, Reply, moment};
pub use picture::{FramePicture, PictureSource, Pictures};
pub use track::{is_camera, is_camera_lane, may_be_camera};

use sw_api_types::cut_text;
use sw_camera_api::CAMERA_TEXT_MAX;
use ww_api::prelude::MaxLen;

/// `text` cut to what an error of the area holds.
pub fn cut(text: &str) -> MaxLen<String, CAMERA_TEXT_MAX> {
    cut_text(text)
}
