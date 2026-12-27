//! What the film tool starts with (PLAT-82): the person's last choices in its menu.

use exact_units::Count;
use exact_units::units::Frame;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The person's last choices in the menu of the film tool. Whether the microphone was on is not kept: it starts off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VideoSettings {
    /// The most frames in a second of a video.
    #[schemars(with = "u8")]
    pub frame_rate: Count<Frame, u8>,
    /// Whether the mouse pointer is on a video.
    pub pointer: bool,
    /// Whether the sound of the lane that plays is on a video.
    pub sound: bool,
    /// The key of the sound card last chosen for a voice, empty for none. No card listens before the microphone is switched on.
    pub card: String,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            frame_rate: Count::new(30),
            pointer: true,
            sound: true,
            card: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{VideoSettings, tool};
    use exact_units::Count;
    use vc_settings::Layer;

    #[test]
    fn a_file_sets_the_choices_of_the_film_tool() {
        let file = "[video]\nframe_rate = 60\nsound = false\ncard = \"sound:usb\"\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let expected = VideoSettings {
            frame_rate: Count::new(60),
            pointer: true,
            sound: false,
            card: "sound:usb".to_owned(),
        };
        assert_eq!(loaded.settings.video, expected);
    }
}
