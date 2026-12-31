//! What a camera adds to the Record panel, and to the bottom bar while one is open (CAM-4).
//!
//! [CameraParts] is the panel's part for the sources that are cameras. It reads them over the session's commands through the
//! gate, and sends each change back as a call. Nothing here opens a camera but a click on Preview, on "Ask for its sizes" or on
//! Record. [OpenCameras] is a window's: it names each open camera on every page, the panel open or not.

mod bar;
mod parts;
mod picture;
mod set_up;
mod words;

pub use bar::{OPEN_CAMERAS, OpenCameras};
pub use parts::CameraParts;
