//! The `picture` and `picture.video` areas of the command API, as an app serves them (AI-33, PLAT-82, PLAT-83).
//!
//! [PictureArea] and [VideoArea] answer the commands. The app takes the pictures through its [Photographer] and makes the
//! films through its [Videographer]; the [Studio] holds both, the clips and the films being made. What the areas need of
//! the app and of its sessions they reach through [PictureHost] and [PicturedSession].

mod host;
#[cfg(not(target_arch = "wasm32"))]
mod lane_sounds;
mod pictures;
mod studio;
mod videos;
mod voices_wanted;

pub use host::{PictureHost, PicturedSession};
#[cfg(not(target_arch = "wasm32"))]
pub use lane_sounds::{lane_sounds, take_of_card};
pub use pictures::{Develop, DevelopSvg, Framed, PICTURE_TASK, PICTURE_WAIT_MAX, Photographer, PictureArea, Svg, Wanted, cameras, viewer};
pub use studio::Studio;
pub use videos::{FilmOf, FilmWanted, RenderWanted, VideoArea, Videographer, end_project, follow_connections};
pub use voices_wanted::{VOICE_ANSWER_MAX, VOICES_WANTED_MAX, VoiceAnswer, VoiceWanted, VoiceWantedId, answer_voice, says};
