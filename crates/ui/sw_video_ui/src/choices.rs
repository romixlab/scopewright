//! How the person films: what the tool's menu remembers. That the microphone was on is no part of it.

use egui::Context;
use sw_across::Across;
use sw_api::sw_picture_api::video::Filming;
use ww_si::units::Frame;
use ww_si::{Count, Percent};

/// The frames a second the menu offers.
pub(crate) const RATES: [Count<Frame, u8>; 3] = [Count::new(10), Count::new(30), Count::new(60)];

/// What the person chose in the tool's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    /// Most frames in a second.
    pub rate: Count<Frame, u8>,
    /// Whether the mouse pointer is on the film.
    pub pointer: bool,
    /// Whether the sound of the lane that plays is on it.
    pub sound: bool,
    /// The key of the sound card chosen last; no card listens for it.
    pub card: Option<String>,
}

impl Default for Choices {
    fn default() -> Self {
        Self { rate: Count::new(30), pointer: true, sound: true, card: None }
    }
}

/// What the person chose, in any window of the app of `ctx`.
pub fn choices(ctx: &Context) -> Choices {
    Across::of(ctx).with(|choices: &mut Choices| choices.clone())
}

/// Makes `choices` those of every window, such as the ones the settings kept.
pub fn set_choices(ctx: &Context, choices: Choices) {
    Across::of(ctx).give(choices);
}

/// How the person's next film is made: until it is stopped, in the size of the screen.
pub fn how(ctx: &Context) -> Filming {
    let Choices { rate, pointer, sound, .. } = choices(ctx);
    Filming { longest: None, rate, scale: Percent::new(100), pointer, sound }
}
