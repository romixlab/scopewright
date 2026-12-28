//! What the start page shows while the session has no track (PLAT-56, SCR-13).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What the start page shows while the session has no track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StartSettings {
    /// What the start page plays above its actions until the first click or key press: the demo that comes with the app
    /// (`shipped`), the script of this PC (`own`), or nothing (`plain`).
    pub page: StartPlays,
    /// The switch of older versions: `false` shows the plain page whatever `start.page` says.
    pub demo_loop: bool,
    /// Opens the demo project with its tour as scripts on the timeline, and plays the shipped start page as a script too. Off:
    /// the project opens without a tour, and the start page plays the demo built into the app. A browser runs no scripts: there
    /// it is as if off.
    pub script_tour: bool,
}

/// What the start page plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StartPlays {
    /// The demo that comes with the app.
    #[default]
    Shipped,
    /// The person's own script, a text on this PC.
    Own,
    /// Nothing: the start actions alone.
    Plain,
}

impl Default for StartSettings {
    fn default() -> Self {
        Self { page: StartPlays::Shipped, demo_loop: true, script_tour: false }
    }
}

impl StartSettings {
    /// What plays, the switch of older versions read too.
    #[must_use]
    pub fn plays(&self) -> StartPlays {
        if self.demo_loop { self.page } else { StartPlays::Plain }
    }
}

#[cfg(test)]
mod tests {
    use super::{StartPlays, StartSettings};
    use vc_settings::Layer;

    /// What plays after a start with the user file `text`.
    fn plays(text: &str) -> StartPlays {
        let tool = crate::tool("0.0.0");
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", text).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        loaded.settings.start.plays()
    }

    #[test]
    fn a_file_chooses_the_start_page() {
        assert_eq!(StartSettings::default().plays(), StartPlays::Shipped);
        assert_eq!(plays("[start]\npage = \"own\"\n"), StartPlays::Own);
        assert_eq!(plays("[start]\npage = \"plain\"\n"), StartPlays::Plain);
    }

    #[test]
    fn the_switch_of_an_older_version_still_turns_the_demo_off() {
        assert_eq!(plays("[start]\ndemo_loop = false\n"), StartPlays::Plain);
        assert_eq!(plays("[start]\ndemo_loop = true\n"), StartPlays::Shipped);
    }

    #[test]
    fn the_demo_project_has_no_tour_until_the_setting_says_so() {
        assert!(!StartSettings::default().script_tour);
        let tool = crate::tool("0.0.0");
        let text = "[start]\nscript_tour = true\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", text).load().expect("it loads");
        assert!(loaded.settings.start.script_tour);
    }
}
