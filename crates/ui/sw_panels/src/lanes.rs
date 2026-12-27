//! What the small lanes of a panel need of the app (TL-379): the session's commands, the window, and how the person wants
//! each lane, which is saved with the layout.

use crate::Home;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api::sw_layouts_api::{PANEL_LANE_SPAN_DEFAULT, PANEL_LANE_SPAN_MAX, PanelLaneLook, PanelLaneScale};
use sw_commands::Commands;
use ww_si::Millis;

/// Most looks kept for one panel: a saved layout may name more.
const LOOKS_MAX: usize = 256;

/// The look of a lane nobody changed.
const DEFAULT: PanelLaneLook = PanelLaneLook { span: PANEL_LANE_SPAN_DEFAULT, scale: PanelLaneScale::FromZero };

/// A look as a layout saves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    #[serde(rename = "span_ms")]
    span: Millis<u32>,
    /// Fitted to its values, not from zero.
    #[serde(default)]
    fitted: bool,
}

/// How the person wants the lanes of a panel, by their names: only those changed. A clone is the same looks.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, Saved>", into = "BTreeMap<String, Saved>")]
pub struct LaneLooks(Arc<Mutex<BTreeMap<String, Saved>>>);

impl From<BTreeMap<String, Saved>> for LaneLooks {
    fn from(looks: BTreeMap<String, Saved>) -> Self {
        Self(Arc::new(Mutex::new(looks)))
    }
}

impl From<LaneLooks> for BTreeMap<String, Saved> {
    fn from(looks: LaneLooks) -> Self {
        looks.held().clone()
    }
}

impl LaneLooks {
    /// Whether no lane was changed: a layout saves nothing then.
    pub fn is_empty(&self) -> bool {
        self.held().is_empty()
    }

    /// How the lane `name` shows its values: the last 8 s from zero while nobody changed it.
    pub fn get(&self, name: &str) -> PanelLaneLook {
        let Some(saved) = self.held().get(name).copied() else {
            return DEFAULT;
        };
        let span = if saved.span.get() == 0 {
            DEFAULT.span
        } else {
            saved.span.min(PANEL_LANE_SPAN_MAX)
        };
        let scale = if saved.fitted {
            PanelLaneScale::Fitted
        } else {
            PanelLaneScale::FromZero
        };
        PanelLaneLook { span, scale }
    }

    /// Keeps `look` for the lane `name`.
    pub fn set(&self, name: &str, look: PanelLaneLook) {
        let mut looks = self.held();
        if look == DEFAULT {
            looks.remove(name);
        } else if looks.contains_key(name) || looks.len() < LOOKS_MAX {
            let fitted = look.scale == PanelLaneScale::Fitted;
            looks.insert(name.to_owned(), Saved { span: look.span, fitted });
        }
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Saved>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the small lanes of a panel are drawn on.
#[derive(Clone)]
pub struct LaneHost {
    commands: Commands,
    home: Home,
    looks: LaneLooks,
}

impl LaneHost {
    /// For a widget of its own, such as the farm; a role's panel has one ([DevicePanel::lanes](crate::DevicePanel::lanes)).
    pub fn new(commands: Commands, home: Home, looks: LaneLooks) -> Self {
        Self { commands, home, looks }
    }

    /// The session's commands, with its live values.
    pub fn commands(&self) -> &Commands {
        &self.commands
    }

    /// The window the panel is in.
    pub fn home(&self) -> &Home {
        &self.home
    }

    /// How the person wants the panel's lanes.
    pub fn looks(&self) -> &LaneLooks {
        &self.looks
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, LaneLooks, PANEL_LANE_SPAN_MAX, PanelLaneLook, PanelLaneScale};
    use ww_si::Millis;

    #[test]
    fn a_changed_look_is_saved_and_one_put_back_is_not() {
        let looks = LaneLooks::default();
        let long = PanelLaneLook { span: Millis::new(30_000), scale: PanelLaneScale::Fitted };
        looks.set("Current", long);
        let saved = serde_json::to_string(&looks).expect("looks are JSON");
        assert_eq!(saved, r#"{"Current":{"span_ms":30000,"fitted":true}}"#);
        let read: LaneLooks = serde_json::from_str(&saved).expect("what was saved reads");
        assert_eq!((read.get("Current"), read.get("VBUS")), (long, DEFAULT));

        looks.set("Current", DEFAULT);
        assert!(looks.is_empty(), "a lane as it was at first is not saved");
    }

    #[test]
    fn a_span_no_lane_can_have_is_not_taken_from_a_layout() {
        let text = r#"{"Long":{"span_ms":900000},"None":{"span_ms":0}}"#;
        let looks: LaneLooks = serde_json::from_str(text).expect("a layout");
        assert_eq!((looks.get("Long").span, looks.get("None").span), (PANEL_LANE_SPAN_MAX, DEFAULT.span));
    }
}
