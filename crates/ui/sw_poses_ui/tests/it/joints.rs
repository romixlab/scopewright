//! The joints bound, changed and freed in the list by clicks, and taken back.

use crate::arm::Viewed;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_panel_testkit::shows;
use sw_poses_api::Sense;
use wire_weaver::CallContext;

fn undo(view: &Viewed) {
    let served = view.bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("one step");
}

#[test]
fn a_joint_is_bound_by_a_click_on_a_track_and_an_undo_frees_it() {
    let mut view = Viewed::unbound();
    view.put(13_000);
    view.says(&["No value, drawn grey: shoulder, lift, elbow, grip"]);
    view.click("shoulder");
    view.click("base/angle");
    // the track says no unit
    view.says(&["the track says no unit: choose one"]);
    assert_eq!(view.set().joints.len(), 1);
    undo(&view);
    view.says(&["No value, drawn grey: shoulder, lift, elbow, grip", "no track moves it"]);
    assert!(view.set().joints.is_empty());
}

#[test]
fn the_direction_is_one_change_and_the_track_is_taken_away_by_another() {
    let mut view = Viewed::bound();
    view.put(13_000);
    view.says(&["30.0°"]);
    view.click("shoulder");
    view.click("Against");
    view.says(&["-30.0°"]);
    assert_eq!(view.set().joints.first().map(|joint| joint.sense), Some(Sense::Against));
    undo(&view);
    view.says(&["30.0°"]);
    view.click("Unbind");
    view.says(&["No value, drawn grey: shoulder"]);
    assert_eq!(view.set().joints.len(), 2);
    undo(&view);
    view.says(&["30.0°"]);
    assert!(!shows(&view.h, "drawn grey"));
}
