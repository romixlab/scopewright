//! The start page's demo loop: scenes whose signals draw the word SCOPEWRIGHT, written into a store of its own
//! (PLAT-56).
//!
//! [Director] plays the loop. Each [Director::advance] moves its clock on, begins the scene due in a store of its own
//! ([Director::captures]), writes what the scene records up to then, and says how the view shows it
//! ([Director::camera]), which never stands still while a scene shows. What takes longer than a frame, the next scene's
//! begin and scene 5's heat map, is made ahead on a thread of its own. The timeline draws that store while the person's session holds no track; the person's
//! session never sees it.
//!
//! Scene 1, bits: [font] draws the word 8 rows high, one bit lane per row, and [bits] gives the samples of 8 lanes at
//! 500 kHz, the word's columns about 81 ms each. One column of the O holds the word again, twice over, down to 7 samples
//! a column.
//!
//! Scene 2, deep zoom (PLAT-57): the view dives into that column of the O, where the word shows again, then into the
//! same column of that word, down to single samples, and comes back out.
//!
//! Scene 3, sound (PLAT-58): a sound records for 6 s, noise whose loudness follows the letters. Its spectrogram,
//! computed as the app computes one, paints the wordmark: the sound is made by an inverse short-time Fourier transform
//! of the wordmark's image.
//!
//! Scene 4, PWM to XY (PLAT-59): two PWM outputs at a 10 kHz carrier record for 8 s, each with its output through a
//! low-pass filter under it. Their duties follow the wordmark's outline at constant speed, so the two filtered outputs,
//! drawn against each other in an XY view ([Director::xy]), trace the word as a pen plotter would. Then the view zooms
//! into a few carrier periods.
//!
//! Scene 5, CAN (PLAT-61): about 10 000 frames of a 500 kbit/s bus whose identifiers draw the wordmark 32 rows
//! high record for 6 s under 8 filter lanes of 16 identifiers each, in which the word appears in densities;
//! the filter lanes then fold into one heat map of frames per identifier, the word at 4 times their height. The filters
//! and the heat map are the app's own producers.
//!
//! [project] writes each scene whole on a run the caller begins, for the demo project to explore (PLAT-60).
//! [arm] is a demo of its own, no scene of the loop: a made robot arm whose elbow loses an encoder step (PLAT-87), with the
//! tumbling sensor of [imu] on its hand.
//! [TOUR] tells which part of the loop's tour goes on when, for the scripts that play it over that project (SCR-13).

mod ahead;
pub mod arm;
pub mod bits;
mod can;
mod creep;
mod director;
pub mod font;
pub mod imu;
mod outline;
mod pen;
pub mod project;
mod pwm;
mod scene;
mod synth;
mod tour;
mod wordmark;
mod zoom;

pub use director::{Camera, DemoError, Director, LOOP, STEP_MAX};
pub use project::{Take, Written, can_filters, can_heat_map};
pub use scene::{CAN_LABEL, FILTERS, GPIO_LABEL, HEAT_MAP_LABEL, Lane, LaneKind, PWM_LABELS, XyPair};
pub use tour::{TOUR, TourPart, TourStretch, scene_start};

/// The demo's name: the demo project's, and the session's while the loop plays over it.
pub const NAME: &str = "Demo";
