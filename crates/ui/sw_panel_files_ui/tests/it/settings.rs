//! A setting of the project in a panel, set by the command of the Data page.

use crate::bench::{PATH, allow, open, put};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{Bench, shows, until};

const PANEL: &str = r#"panel view title="View" words=1 {
    uses {
        setting timeline-fold-lanes help="Whether the lanes start folded"
    }
    switch fold to=timeline-fold-lanes label="Fold the lanes"
}
"#;

#[test]
fn a_switch_sets_the_setting_of_the_project() {
    let bench = Bench::start();
    put(&bench, PATH, PANEL);
    let mut h = open(&bench);
    until(&mut h, "the list", |h| shows(h, "sets the project setting timeline.fold_lanes"));
    allow(&mut h);
    let folds = || bench.commands.settings_of(bench.commands.focused()).timeline.fold_lanes;
    let before = folds();
    h.get_by_label("Fold the lanes").click_accesskit();
    until(&mut h, "the setting", |_| folds() != before);
    let now = if folds() { "Fold the lanes: on" } else { "Fold the lanes: off" };
    until(&mut h, "the switch", |h| shows(h, now));
}
