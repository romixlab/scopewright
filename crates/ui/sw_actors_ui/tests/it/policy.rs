//! The policy editor: a draft with Undo until Save policy puts it in force.

use crate::Bench;
use egui_kittest::kittest::Queryable;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::{ActorKind, ActorMatch, Decision, Effects, PolicyOwned};
use wire_weaver::CallContext;

fn in_force(bench: &Bench) -> PolicyOwned {
    futures_lite::future::block_on(bench.served.actors().policy(&CallContext::local())).expect("the person reads the policy")
}

#[test]
fn an_added_rule_is_a_draft_until_saved() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let before = in_force(&bench).rules.len();
    assert!(crate::disabled(&h, "Save policy"), "nothing to save yet");
    assert!(crate::disabled(&h, "Reset to default"), "the default is in force");

    h.get_by_label("Add rule").click();
    h.run_steps(2);
    h.get_by_label("Policy (edited, not saved)");
    assert!(!crate::disabled(&h, "Save policy"), "the draft can be saved");
    let red = ve_theme::Tokens::of(&h.ctx, h.ctx.theme()).colors.primary;
    assert!(!sw_ui_testkit::filled_with(&h, "Save policy", red), "a Save is a plain button (AI-3)");
    assert_eq!(in_force(&bench).rules.len(), before, "a draft changes nothing in force");

    h.get_by_label("Save policy").click();
    h.run_steps(4);
    let rules = in_force(&bench).rules;
    assert_eq!(rules.len(), before + 1, "the saved policy has the new rule");
    let added = rules.last().expect("a rule");
    assert_eq!(added.actor, ActorMatch::Kind(ActorKind::Agent));
    assert_eq!(added.effects, Effects::READ);
    assert_eq!(added.decision, Decision::Ask);
    h.get_by_label("Policy");
}

#[test]
fn undo_takes_back_a_removed_rule() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let rules = in_force(&bench).rules.len();
    h.get_all_by_label("Remove rule").next().expect("a rule to remove").click();
    h.run_steps(2);
    h.get_by_label("Policy (edited, not saved)");
    assert_eq!(h.get_all_by_label("Remove rule").count(), rules - 1, "one row fewer in the draft");

    h.get_by_label("Undo").click();
    h.run_steps(2);
    h.get_by_label("Policy");
    assert_eq!(h.get_all_by_label("Remove rule").count(), rules, "the row is back");
}
