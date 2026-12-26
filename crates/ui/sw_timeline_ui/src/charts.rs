//! What the views that draw on the chart core (`ve_chart_ui`) share: the timeline's wheel keys.

use eventfull_view::WheelKey;
use ve_chart_ui::{Gestures, HeldKey};

/// The wheel keys of a chart in `ctx`: those of the timeline's preset.
pub(crate) fn gestures(ctx: &egui::Context) -> Gestures {
    let keys = eventfull_timeline::input::input_map(ctx).wheel;
    let held = |key| match key {
        WheelKey::Command => HeldKey::Command,
        WheelKey::Alt => HeldKey::Alt,
        WheelKey::Shift => HeldKey::Shift,
    };
    Gestures {
        zoom: held(keys.zoom()),
        along: held(keys.along()),
        fast: held(keys.fast()),
    }
}
