//! Films of the app (PLAT-82) and of recorded time (PLAT-83): the app's side of `picture.video`.
//!
//! `live` films a window with the reel of `ve_picture`, `camera` cuts and blanks each frame for the one who looks, `render`
//! draws a stretch of time off screen, `shown` hangs `sw_video_ui` into the windows.
// TODO(PLAT-82): give the session's commands a `Videographer` over `live` and `render`

mod camera;
mod live;
mod render;
mod shown;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_video as _;
use sw_video_ui as _;
