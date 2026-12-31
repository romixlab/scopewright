//! The Camera view (CAM-2): the frame of a recorded camera at the playhead.
//!
//! It is the widget kind [CAMERA_VIEW], opened on the track of a camera. The frame, its number and its time are read through
//! the commands of `camera`, and a step is one of them, so an agent does the same. The picture comes from
//! [sw_camera::Pictures], where the app has one that decodes.

mod keys;
mod model;
mod panel;
mod place;
mod widget;

pub use widget::{CAMERA_VIEW, CameraWidget};
