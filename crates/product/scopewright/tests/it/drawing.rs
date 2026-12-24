//! What a browser page draws with (PLAT-6): the bottom bar's word for it, the way from there to the Drawing page of
//! Settings, and what both say of a backend the page cannot have.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use scopewright::{Drawing, Refused};
use ve_gpu::web::Choice;

use crate::settled::TestSession;
use crate::ui::{Settled, app_started, layered};

/// Why a page over plain http has no WebGPU.
const PLAIN_HTTP: &str = "Browsers offer WebGPU only to pages from https or localhost.";

/// A page that draws with WebGL2, `setting` kept, WebGPU refused for [PLAIN_HTTP].
fn webgl_only(setting: Choice) -> Drawing {
    Drawing {
        in_use: "WebGL2",
        setting,
        forced: None,
        refused: vec![Refused {
            backend: Choice::WebGpu,
            why: PLAIN_HTTP.to_owned(),
            failed: false,
        }],
        keep: Box::new(|_| Ok(())),
    }
}

fn page(drawing: Drawing) -> Harness<'static, Settled> {
    let mut h = app_started(TestSession::new("roman", [1; 16]), layered(&[]));
    let ctx = h.ctx.clone();
    h.state().app().show_drawing(&ctx, drawing);
    h.run_steps(4);
    h
}

#[test]
fn the_bottom_bar_names_what_draws_and_opens_its_settings() {
    let mut h = page(webgl_only(Choice::Auto));
    assert!(h.query_by_label_contains("Draws with WebGL2, not WebGPU").is_none(), "nobody asked for WebGPU");
    h.get_by_role_and_label(Role::Button, "WebGL2").click();
    h.run_steps(6);
    h.get_by_label_contains("Draws with WebGL2 now");
    h.get_by_label_contains(PLAIN_HTTP);
}

#[test]
fn a_backend_the_page_cannot_have_is_off_in_settings() {
    let mut h = page(webgl_only(Choice::Auto));
    h.state_mut().app_mut().open_settings("drawing");
    h.run_steps(6);
    assert!(h.get_by_role_and_label(Role::RadioButton, "WebGPU").accesskit_node().is_disabled());
    assert!(!h.get_by_role_and_label(Role::RadioButton, "WebGL2").accesskit_node().is_disabled());
}

#[test]
fn a_kept_choice_that_cannot_start_is_told_once() {
    let h = page(webgl_only(Choice::WebGpu));
    let told: Vec<_> = h.get_all_by_label_contains("Draws with WebGL2, not WebGPU").collect();
    assert_eq!(told.len(), 1, "one toast");
}
