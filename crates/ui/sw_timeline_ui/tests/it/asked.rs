//! The timeline calls no item of a device, and of the commands a person is asked about only what its own dialog names (DEV-27).

use std::path::Path;
use sw_ui_testkit::asked::{AskedCall, asked_calls, device_calls};

#[test]
fn the_timeline_runs_no_dangerous_call_that_its_dialog_does_not_name() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // the dialog of a keep rule says that older data goes, and its button sets the rule
    let named = [AskedCall::new("keep_rules/calls.rs", "set")];
    assert_eq!(asked_calls(&src).expect("the sources are readable"), named);
    assert!(device_calls(&src).expect("the sources are readable").is_empty(), "it calls no device");
}
