//! The palette, the shortcuts, the menus and the pages of the app call no item of a device, and of the commands a person is asked
//! about only those that a question or a button of their own names (DEV-27). The entries of modules ask as `sw_module_menus` does.

use std::path::Path;
use sw_ui_testkit::asked::{AskedCall, asked_calls, device_calls};

#[test]
fn the_app_runs_no_dangerous_call_that_its_question_does_not_name() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let named = [
        // after the answer Discard of the quit's own question
        AskedCall::new("app/quit.rs", "discard_and_close"),
        // the button Delete for good, which confirms by itself
        AskedCall::new("storage_page.rs", "delete_off_timeline"),
    ];
    assert_eq!(asked_calls(&src).expect("the sources are readable"), named);
    assert!(device_calls(&src).expect("the sources are readable").is_empty(), "it calls no device");
}
