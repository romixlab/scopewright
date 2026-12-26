use super::{Args, BindingKey, Gate, Leave};
use crate::Commands;
use crate::data_steps::TRYING;
use serde_json::json;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api_types::Effects;
use sw_session_host::lock::locked;
use sw_session_host::{Clock as _, SystemClock, Threads};
use wire_weaver::CallContext;
use wire_weaver::authorize::{Access, Payload, PayloadKind, Place, Resource, Step, Verdict};
use ww_self::{ApiItemKindOwned, ValueOwned};

/// A gate that the person's calls go through.
fn gate() -> Gate {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("bench", Settings::default(), clock.now()).expect("the person joins");
    Gate::new(Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]).process.clone())
}

/// Whether the gate reads the arguments of a call to `names` that the person makes, which it lets run.
fn reads_args(names: &[&str], effects: Effects) -> bool {
    let gate = gate();
    let steps: Vec<Step<'_>> = names.iter().map(|name| Step::new(name, 0, None, effects, None)).collect();
    let place = Place::Absolute(vec![0; names.len()]);
    let resource = Resource::new(Access::Call, &place, None, false, Some(&steps), None)
        .with_payload(Some(Payload::wire(PayloadKind::Args, &[1, 2, 3])));
    let args = Args::of(&resource);
    let verdict = gate.ruled(&CallContext::local(), (&resource, &args));
    assert!(matches!(verdict, Verdict::Allow | Verdict::AllowFor(_)), "{names:?} runs");
    args.read.get().is_some()
}

#[test]
fn a_call_that_runs_at_once_never_writes_its_arguments_out() {
    assert!(!reads_args(&["capture", "append"], Effects::EDIT), "a thousand items stay as they came");
    assert!(reads_args(&["session", "exports", "preview"], Effects::READ), "the format tells the program");
}

/// Two tries of one caller at once: each finds the leave of its own module alone, also where its table is long.
#[test]
fn a_try_finds_no_leave_of_a_try_of_another_module() {
    let api = crate::api();
    let mut path = Vec::new();
    let mut level = &api.root;
    let mut names = TRYING.split('.').peekable();
    let params = loop {
        let name = names.next().expect("the path ends at a method");
        let item = level.items.iter().find(|item| item.ident.as_str() == name).expect("an item of the path");
        path.push(item.id.0);
        if names.peek().is_some() {
            level = item.get_as_level(&api).expect("an area");
        } else if let ApiItemKindOwned::Method { args, .. } = &item.kind {
            break args;
        }
    };
    let steps: Vec<Step<'_>> = TRYING.split('.').map(|name| Step::new(name, 0, None, Effects::READ, None)).collect();
    let place = Place::Absolute(path.clone());
    let gate = gate();
    let cx = CallContext::local();
    for (rows, cells, is_long) in [(1, 1, false), (10_000, 10, true)] {
        let row = json!({"cells": vec![json!({"Number": 1.5}); cells]});
        let columns = json!([{"name": "x", "unit": "V", "kind": "Number", "role": "Measured"}]);
        let table = json!({"Given": {"name": "Sweep", "columns": columns, "rows": vec![row; rows], "conditions": []}});
        let input = json!({"input": 0, "table": table, "columns": [{"column": "x", "need": 0}]});
        let step = json!({"module": "org.example.one", "id": "smooth"});
        let args = json!({"new": {"step": step, "inputs": [input], "settings": "", "rows": "3 row"}});
        let values = ww_json::Codec::new(&api).scaled().args_from_json(&args, params).expect("arguments of a try");
        let bytes = ValueOwned::ser_args_dyn(&values, params, &api).expect("bytes");
        let resource = Resource::new(Access::Call, &place, Some(&path), false, Some(&steps), Some(&api))
            .with_payload(Some(Payload::wire(PayloadKind::Args, &bytes)));
        let shown = Args::of(&resource);
        assert_eq!(shown.whole().is_none(), is_long, "a long table is cut for the person");
        let verdict = gate.ruled(&cx, (&resource, &shown));
        assert!(matches!(verdict, Verdict::Allow | Verdict::AllowFor(_)), "the person may: {verdict:?}");
        let take = |module: &str| {
            let key = BindingKey::of(&cx, Access::Call, TRYING).with_module(module);
            locked(&gate.process.bindings).take(&key, None, &[])
        };
        assert!(matches!(take("org.example.two"), Leave::Unasked), "nothing is left for another; rows: {rows}");
        assert!(matches!(take("org.example.one"), Leave::Given(_)), "its own is still there; rows: {rows}");
    }
}
