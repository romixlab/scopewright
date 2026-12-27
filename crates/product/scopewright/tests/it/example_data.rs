//! The example data of the Data page (DATA-1): a click has a script of the app make its tables.

use crate::open::until;
use crate::settled::TestSession;
use crate::ui::{app_started, layered};
use egui_kittest::kittest::Queryable as _;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_script_rhai::Rhai;
use sw_settings::ScriptsSettings;

#[test]
fn a_click_puts_the_example_tables_into_an_empty_project() {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let mut h = app_started(session, layered(&[]));
    h.state_mut().app_mut().show_page(Page::Data);
    h.run_steps(4);
    h.get_by_label("Put in example data").click();
    until(&mut h, "both tables", |h| h.query_by_label("Tables, 2").is_some());
    until(&mut h, "the script stays", |h| h.query_by_label("Scripts, 1").is_some());
}

/// Without a language for scripts, the reason is told and nothing is left behind.
#[test]
fn an_app_without_scripts_says_why_there_is_no_example() {
    let mut h = app_started(TestSession::new("roman", [1; 16]), layered(&[]));
    h.state_mut().app_mut().show_page(Page::Data);
    h.run_steps(4);
    h.get_by_label("Put in example data").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("The example data was not put in").is_some());
    h.get_by_label("Tables, 0");
}
