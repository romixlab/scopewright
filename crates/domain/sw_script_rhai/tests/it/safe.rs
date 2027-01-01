//! Values a script declares as safe (SCR-9): what the check reads, and what the dongle has after each end of a run.

use crate::checks::{BENCH, on_bench};
use crate::ends::puts_back;
use crate::gate::{Bench, LEAVE_ON, VBUS_MODE, agent, person};
use futures_lite::future::block_on;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, RuleOwned};
use sw_script::complete::complete;
use sw_script::{Checked, Language as _, Value, check, fake_table};
use sw_script_api::{ScriptRunStateOwned, ScriptUse, Scripts as _, ScriptsError, TextPlace};
use sw_script_rhai::Rhai;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// Declares plug VBUS off.
const SAFE: &str = r##"safe(#{ "pw0.plug.vbus_mode": "ForceOff" });"##;
/// Switches plug VBUS on with another limit than `LEAVE_ON`.
const OTHER: &str = r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.2 V") } };"##;
/// Says that it goes on, and waits.
const WAITS: &str = r#"print("on"); sleep(q("1 h"));"#;

/// The lines and the messages of the errors in `found`.
fn errors(found: &Checked) -> Vec<(u32, String)> {
    let errors = found.findings.iter();
    errors.map(|noted| (noted.at.expect("it has a line").line, noted.message.clone())).collect()
}

/// A bench whose supply was on with another limit before the run.
fn was_on() -> Bench {
    let bench = Bench::new();
    bench.ended(bench.start(&person(), OTHER, true).expect("it starts"));
    assert!(bench.vbus_mode().contains("ForceOn"), "{}", bench.vbus_mode());
    bench
}

#[test]
fn the_declaration_is_read_with_its_lines() {
    let text = "// scopewright 47\n// Says what it does.\nsafe(#{\n  \"pw0.plug.vbus_mode\": \"ForceOff\",\n  \"devices.pw0.vio.level\": q(\"0 V\"),\n  \"pw0.supply.relay\": false,\n});";
    let found = on_bench(text);
    assert!(found.findings.is_empty(), "{:?}", found.findings);
    let safe: Vec<_> = found.safe.iter().map(|safe| (safe.at.line, safe.path.as_str())).collect();
    assert_eq!(safe.len(), 3);
    for entry in [(4, VBUS_MODE), (5, "devices.pw0.vio.level"), (6, "devices.pw0.supply.relay")] {
        assert!(safe.contains(&entry), "{entry:?} in {safe:?}");
    }
    let off = found.safe.iter().find(|safe| safe.path == VBUS_MODE).expect("it is there");
    assert_eq!(off.value, Value::Text("ForceOff".to_owned()));
    assert!(found.calls.is_empty(), "the declaration is no command: {:?}", found.calls);
}

#[test]
fn a_declaration_in_the_wrong_place_or_form_is_an_error_with_its_line() {
    for (text, line, says) in [
        (format!("{SAFE}\n{SAFE}"), 2, "once"),
        (format!("let a = 1;\n{SAFE}"), 2, "first"),
        (format!("print(1);\nif true {{\n{SAFE}\n}}"), 3, "first"),
        (format!("fn off() {{\n{SAFE}\n}}\noff();"), 2, "first"),
        ("let a = 1;\non_end(|| {\n  safe(#{});\n});".to_owned(), 3, "first"),
        ("safe(#{\n \"pw0.plug.vbus_mode\": \"Force\" + \"Off\" });".to_owned(), 2, "written out"),
        ("safe(#{\n \"pw0.vio.level\": pw0.vio.level });".to_owned(), 2, "written out"),
        ("safe(\"pw0.plug.vbus_mode\");".to_owned(), 1, "one map"),
    ] {
        let found = on_bench(&text);
        let errors = errors(&found);
        assert!(errors.iter().any(|(at, message)| *at == line && message.contains(says)), "{text}: {errors:?}");
    }
    let analysis = format!("{SAFE}\nfn analyse(input, settings) {{ }}");
    let found = Rhai.check(&analysis, ScriptUse::Analysis, &fake_table());
    let first = check::first_error(&found).expect("it sets nothing");
    assert!(first.message.contains("only a program"), "{first:?}");
}

#[test]
fn a_value_the_property_does_not_take_is_an_error_with_its_line() {
    for (entry, says) in [
        (r#""pw0.plug.vbus_mod": "ForceOff""#, "vbus_mod"),
        (r#""pw0.plug.vbus_cycle": "ForceOff""#, "no property"),
        (r#""pw0.plug.vbus": "Off""#, "only be read"),
        (r#""pw0.plug.vbus_mode": "Off""#, "vbus_mode"),
        (r#""pw0.vio.level": q("0 A")"#, "level"),
        (r#""pw0.vio.level": 0"#, "level"),
        (r#""pw0.plug.vbus_mode": "ForceOff", "devices.pw0.plug.vbus_mode": "ForceOff""#, "twice"),
    ] {
        let found = on_bench(&format!("safe(#{{\n {entry} }});"));
        let errors = errors(&found);
        assert!(errors.iter().any(|(line, message)| *line == 2 && message.contains(says)), "{entry}: {errors:?}");
    }
}

#[test]
fn a_wrong_declaration_refuses_the_run_before_its_first_call() {
    let bench = Bench::new();
    let text = format!("safe(#{{\n \"pw0.plug.vbus_mode\": \"Off\" }});\n{LEAVE_ON}");
    let refused = bench.start(&person(), &text, true).expect_err("the value is none");
    assert!(
        matches!(&refused, CallError::Api(ScriptsError::Faulty { at }) if at.is_some_and(|at| at.line == 2)),
        "it names the line: {refused:?}"
    );
    assert_eq!(bench.vbus_mode(), "ForceOff", "nothing was switched on");
    assert!(bench.acts().iter().all(|(_, path)| path != VBUS_MODE), "nothing was written");
}

#[test]
fn a_normal_a_failed_and_a_stopped_end_leave_the_safe_value() {
    for before in [Bench::new, was_on, puts_back] {
        for end in ["", "throw \"broken\";", WAITS] {
            let bench = before();
            let run = bench.start(&person(), &format!("{SAFE}\n{LEAVE_ON}\n{end}"), true).expect("it starts");
            if end == WAITS {
                bench.until(|| bench.lines(run).iter().any(|line| line == "on").then_some(()));
                assert!(bench.vbus_mode().contains("ForceOn"), "it is on");
                bench.stop(run);
            }
            let ended = bench.ended(run);
            assert_eq!(bench.vbus_mode(), "ForceOff", "after `{end}`: {ended:?}");
            assert!(ended.left_on.is_empty(), "nothing is left on: {:?}", ended.left_on);
        }
    }
}

#[test]
fn the_safe_value_wins_over_on_end_and_the_value_from_before() {
    let bench = puts_back();
    bench.mock.with(|state| state.vio_mv = 1_800);
    let text = r#"safe(#{ "pw0.vio.level": q("0 V") });
        on_end(|| { print("on_end"); pw0.vio.level = q("2.5 V"); });
        pw0.vio.level = q("3.3 V");"#;
    let run = bench.start(&person(), text, true).expect("it starts");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Done);
    let lines = bench.lines(run);
    assert_eq!(lines.last().map(String::as_str), Some("on_end"), "{lines:?}");
    assert_eq!(bench.mock.look(|state| state.vio_mv), 0, "set after on_end, and not put back to 1.8 V");
}

#[test]
fn only_what_the_run_wrote_is_set_and_the_last_written_first() {
    let bench = was_on();
    let text = r#"safe(#{ "pw0.plug.vbus_mode": "ForceOff", "pw0.vio.level": q("0 V"), "pw0.header.relay": false });
        pw0.vio.level = q("3.3 V");
        pw0.header.relay = true;"#;
    let ended = bench.ended(bench.start(&person(), text, true).expect("it starts"));
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    assert!(bench.vbus_mode().contains("ForceOn"), "the run did not write it: {}", bench.vbus_mode());
    assert_eq!(bench.mock.look(|state| (state.vio_mv, state.relay)), (0, false));
    let acts = bench.acts();
    let writes: Vec<_> = acts.iter().filter(|(actor, _)| *actor == ended.actor).map(|(_, path)| path.as_str()).collect();
    let (level, relay) = ("devices.pw0.vio.level", "devices.pw0.header.relay");
    assert_eq!(writes, [level, relay, relay, level]);
}

#[test]
fn a_safe_value_that_is_refused_is_told_and_the_others_go_out() {
    let bench = Bench::new();
    let text = format!(
        r#"safe(#{{ "pw0.plug.vbus_mode": "ForceOff", "pw0.header.relay": true }});
        {LEAVE_ON}
        pw0.header.relay = false;
        {WAITS}"#
    );
    let run = bench.start(&person(), &text, true).expect("it starts");
    bench.until(|| bench.lines(run).iter().any(|line| line == "on").then_some(()));
    bench.mock.with(|state| state.expander_down = true);
    bench.stop(run);
    bench.ended(run);
    let lines = bench.lines(run);
    let told = lines.iter().find(|line| line.contains("could not be set to its safe value"));
    let told = told.unwrap_or_else(|| panic!("it is told: {lines:?}"));
    assert!(told.starts_with("`devices.pw0.header.relay` could not be set to its safe value: "), "{told}");
    assert_eq!(bench.vbus_mode(), "ForceOff", "the supply went off all the same");
}

#[test]
fn a_stopped_agents_script_leaves_the_safe_value() {
    let bench = Bench::new();
    let run = bench.agent_runs(&format!("{SAFE}\n{LEAVE_ON}\n{WAITS}"));
    block_on(bench.served.actors().stop(&person(), None)).expect("the person stops the agent");
    assert!(bench.left_on(run).is_empty());
    assert_eq!(bench.vbus_mode(), "ForceOff", "without a question");
}

#[test]
fn a_declaration_beyond_the_rights_of_an_agent_refuses_its_run() {
    let bench = Bench::new();
    let mut policy = block_on(bench.served.actors().policy(&person())).expect("readable");
    let mut rules = policy.rules.to_vec();
    rules.insert(
        0,
        RuleOwned {
            actor: ActorMatch::Kind(ActorKind::Agent),
            device: DeviceMatchOwned::Any,
            effects: Effects::ACTUATE,
            decision: Decision::Refuse,
        },
    );
    policy.rules = MaxLen::new(rules).expect("one rule more");
    block_on(bench.served.actors().set_policy(&person(), policy)).expect("the person sets it");
    let refused = bench.start(&agent(), &format!("{SAFE}\nprint(1);"), true).expect_err("it may not write it");
    assert!(
        matches!(&refused, CallError::Api(ScriptsError::Faulty { at: Some(at) }) if at.line == 1),
        "{refused:?}"
    );
    bench.ended(bench.start(&person(), &format!("{SAFE}\nprint(1);"), true).expect("the person may"));
}

#[test]
fn completion_offers_the_properties_and_their_values() {
    let names_after = |text: &str| -> Vec<String> {
        let column = u32::try_from(text.chars().count()).expect("a short text") + 1;
        let offered = complete(text, TextPlace { line: 1, column }, ScriptUse::Program, &BENCH);
        offered.entries.into_iter().map(|entry| entry.name).collect()
    };
    let has = |text: &str, name: &str| names_after(text).iter().any(|offered| offered == name);
    let mode = r#""pw0.plug.vbus_mode""#;
    assert!(has("saf", "safe"));
    assert!(has("safe(#{ ", mode), "{:?}", names_after("safe(#{ "));
    assert!(!has("safe(#{ ", r#""pw0.plug.vbus""#), "it can only be read");
    assert!(has(r#"safe(#{ "pw0.plug"#, mode), "behind the quote");
    assert!(!has(&format!(r#"safe(#{{ {mode}: "ForceOff", "#), mode), "each one once");
    assert!(has(&format!("safe(#{{ {mode}: "), r#""ForceOff""#), "its values");
}

#[test]
fn only_a_person_takes_the_guard_off_a_device() {
    let bench = Bench::new();
    let run = bench.goes_on(&format!("{SAFE}\n{LEAVE_ON}\n{WAITS}"));
    let leave = |cx| block_on(bench.served.scripts().leave_unguarded(&cx, run));
    let refused = leave(agent()).expect_err("an agent may not");
    assert!(!matches!(refused, CallError::Api(_)), "its rights refuse it: {refused:?}");
    // the person's call goes through; the dongle guards nothing
    assert!(matches!(leave(person()), Err(CallError::Api(ScriptsError::NotLeft))));

    let from_a_script = bench.start(&person(), &format!("scripts.leave_unguarded({});", run.0), true);
    if let Ok(run) = from_a_script {
        let ended = bench.ended(run);
        assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "a person's script may not: {ended:?}");
        assert!(
            bench.lines(run).iter().all(|line| !line.contains("without a host")),
            "nothing was asked of a device"
        );
    }
    assert!(!bench.lines(run).iter().any(|line| line.contains("go on without a host")), "nothing was left");
    bench.stop(run);
    bench.ended(run);
}

#[test]
fn only_a_person_sees_and_clears_the_list_of_the_texts_of_other_pcs() {
    let bench = Bench::new();
    let scripts = || bench.served.scripts();
    let seen = block_on(scripts().far_texts(&agent())).expect_err("an agent may not see it");
    let cleared = block_on(scripts().clear_far_texts(&agent())).expect_err("an agent may not clear it");
    assert!(
        !matches!(seen, CallError::Api(_)) && !matches!(cleared, CallError::Api(_)),
        "its rights refuse both"
    );

    // a person's script is no person; where it starts at all, its call fails
    for call in ["scripts.clear_far_texts();", "print(scripts.far_texts());"] {
        if let Ok(run) = bench.start(&person(), &format!("{call}\nprint(\"past it\");"), true) {
            let ended = bench.ended(run);
            assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "{call}: {ended:?}");
            assert!(bench.lines(run).iter().all(|line| !line.contains("past it")), "{call}");
        }
    }

    block_on(scripts().clear_far_texts(&person())).expect("the person may");
    assert_eq!(block_on(scripts().far_texts(&person())).expect("the person may").count.get(), 0);
}
