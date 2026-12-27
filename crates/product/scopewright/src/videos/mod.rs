//! Films of the app (PLAT-82) and of recorded time (PLAT-83): the app's side of `picture.video`.
//!
//! `live` films a window with the reel of `ve_picture`, `camera` cuts and blanks each frame for the one who looks, `render`
//! draws a stretch of time off screen, `shown` hangs `sw_video_ui` into the windows.

#[cfg(not(target_arch = "wasm32"))]
mod camera;
#[cfg(not(target_arch = "wasm32"))]
mod live;
#[cfg(target_arch = "wasm32")]
#[path = "live/absent.rs"]
mod live;
mod render;
mod shown;

use eframe::egui::Rect;
use sw_across::WindowId;
use sw_api::sw_picture_api::video::ClipId;
use ww_si::Percent;

pub(crate) use live::{Films, follow, follow_drawn};

// The edge of the crate map; it goes once `shown` names the crate.
use sw_video_ui as _;

/// A film of the screen, for its outline and its chip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FilmShown {
    pub(crate) clip: ClipId,
    pub(crate) window: WindowId,
    /// Where the subject is in its window; `None` while it is not on screen.
    pub(crate) place: Option<Rect>,
    /// Whether all of the window is filmed.
    pub(crate) is_window: bool,
    pub(crate) voice: Option<VoiceNow>,
}

/// How the voice of a film stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VoiceNow {
    /// The loudest it was a moment ago, against full scale.
    pub(crate) level: Percent<u8>,
    pub(crate) is_muted: bool,
    /// Whether its card is not there: the film has silence for it.
    pub(crate) is_gone: bool,
}
