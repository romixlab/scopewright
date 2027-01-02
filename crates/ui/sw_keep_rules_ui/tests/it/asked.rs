//! The dangerous calls of the keep rules: a person's click runs one without a question, so a dialog has to name it.

use std::path::Path;
use sw_ui_testkit::asked::{AskedCall, asked_calls, device_calls};

#[test]
fn the_keep_rules_run_no_dangerous_call_that_their_dialog_does_not_name() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // the dialog of a keep rule says that older data goes, and its button sets the rule
    let named = [AskedCall::new("calls.rs", "set")];
    assert_eq!(asked_calls(&src).expect("the sources are readable"), named);
    assert!(device_calls(&src).expect("the sources are readable").is_empty(), "it calls no device");
}
