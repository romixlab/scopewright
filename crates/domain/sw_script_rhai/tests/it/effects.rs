//! The list of what a text can reach: nothing it does is left out.

use crate::TRACK;
use crate::checks::{on_arrays, on_bench, on_slots};
use std::time::{Duration, Instant};
use sw_api_types::Effects;
use sw_script::{Checked, Named, check, effects};

/// Longest a check of a text at the size limit may take, on a slow PC without optimization.
const CHECK_MAX: Duration = Duration::from_secs(20);
/// The size of the longest text the app takes, in bytes.
const TEXT_LEN: usize = 48_000;

/// The calls of `found` with a path, each path with whether it only reads.
fn named(found: &Checked) -> Vec<(&str, bool)> {
    let mut named: Vec<_> = found
        .calls
        .iter()
        .filter_map(|call| Some((call.path.as_deref()?, call.effects.is_read())))
        .collect();
    named.sort_unstable();
    named.dedup();
    named
}

/// The calls of `found` without a path.
fn unnamed(found: &Checked) -> Vec<&Named> {
    found.calls.iter().filter(|call| call.path.is_none()).collect()
}

/// Whether the list of `text` has the call `path`, which does more than read.
fn lists(text: &str, path: &str) -> bool {
    effects::risky(&on_bench(text).calls).contains(path)
}

#[test]
fn a_call_is_listed_wherever_it_stands() {
    let texts = [
        ("in a function never called", "fn never() { pw0.supply.enable(); }"),
        ("in a closure", "let f = || pw0.supply.enable(); print(1);"),
        ("in the end", "on_end(|| pw0.supply.enable());"),
        ("through a variable with a device", "let d = pw0; d.supply.enable();"),
        ("through a variable with an area", "let s = pw0.supply; s.enable();"),
        ("through a parameter", "fn on(d) { d.supply.enable(); } on(pw0);"),
        ("through a list", "for d in [pw0] { d.supply.enable(); }"),
        ("through what a function gives back", "fn dut() { pw0 } dut().supply.enable();"),
        ("through this", "fn on() { this.supply.enable(); } let d = pw0; d.on();"),
        ("in a closure a list calls", "[pw0].for_each(|| this.supply.enable());"),
    ];
    for (place, text) in texts {
        assert!(lists(text, "devices.pw0.supply.enable"), "{place}: {:?}", on_bench(text));
    }
}

#[test]
fn a_listed_call_has_its_effects_and_its_place() {
    let found = on_bench("let d = pw0;\n  d.meter.reset_totals();");
    let call = found.calls.iter().find(|call| call.path.as_deref() == Some("devices.pw0.meter.reset_totals"));
    let call = call.expect("it is listed");
    assert!(!call.effects.is_read(), "{call:?}");
    assert_eq!(call.at.line, 2, "{call:?}");
}

#[test]
fn a_call_that_cannot_be_named_is_listed_as_destructive() {
    let found = on_bench("fn never(d) { d.enable(); }");
    let calls = unnamed(&found);
    assert_eq!(calls.len(), 1, "{found:?}");
    assert_eq!(calls[0].effects, Effects::DESTRUCTIVE);
    assert!(effects::risky(&found.calls).is_empty(), "no path covers it, so the gate asks");
}

#[test]
fn a_read_that_cannot_be_named_is_listed_as_a_read() {
    for text in ["fn never(d) { print(d.level); }", "fn never(d, name) { print(d[name]); }"] {
        let found = on_bench(text);
        let calls = unnamed(&found);
        assert_eq!(calls.len(), 1, "{text}: {found:?}");
        assert!(calls[0].effects.is_read(), "{text}: it changes nothing: {found:?}");
        assert!(effects::risky(&found.calls).is_empty(), "{text}: nothing new to ask the person about");
    }
    let found = on_bench("fn never(d) { d.level = 1; }");
    assert_eq!(unnamed(&found)[0].effects, Effects::DESTRUCTIVE, "a write is no read: {found:?}");
}

#[test]
fn a_write_of_a_property_is_no_read() {
    let texts = [
        "pw0.vio.level = q(\"3.3 V\");",
        "pw0.vio.level += q(\"0.1 V\");",
        "let v = pw0.vio; v.level = q(\"3.3 V\");",
        "pw0.vio[\"level\"] = q(\"3.3 V\");",
    ];
    for text in texts {
        assert_eq!(named(&on_bench(text)).iter().filter(|call| !call.1).count(), 1, "{text}: {:?}", on_bench(text));
        assert!(lists(text, "devices.pw0.vio.level"), "{text}");
    }
}

#[test]
fn a_property_that_is_only_read_is_a_read() {
    for text in [
        "print(pw0.vio.level);",
        "let a = pw0.vio.level;",
        "print(`${pw0.vio.level}`);",
        "print(pw0.vio.level.to_string());",
    ] {
        assert_eq!(named(&on_bench(text)), [("devices.pw0.vio.level", true)], "{text}");
    }
}

#[test]
fn a_text_that_hides_a_call_is_seen_through() {
    let texts = [
        ("an alias", "let a = pw0; let b = a; let c = b.supply; c.enable();"),
        ("a closure in a map", "let m = #{ start: |d| d.supply.enable() }; m.start(pw0);"),
        ("a function by its name", "let f = Fn(\"enable\"); f.call(pw0.supply);"),
        ("a name made at the run", "let f = Fn(\"ena\" + \"ble\"); f.call(pw0.supply);"),
        ("a shadowed role", "let session = pw0; session.supply.enable();"),
        ("an index made at the run", "let n = \"sup\" + \"ply\"; pw0[n].enable();"),
        ("a text with a call in it", "print(`${pw0.supply.enable()}`);"),
        ("a default branch", "let a = 1; if a == 2 { } else { let d = pw0; d.supply.enable(); }"),
        ("a switch", "switch 3 { 1 => (), _ => pw0.supply.enable() }"),
        ("after a return", "fn f() { return 1; pw0.supply.enable(); } f(); return; "),
        ("a name for a list", "[pw0.supply].map(\"enable\");"),
        ("a closure that captured it", "let s = pw0.supply; let f = || s.enable(); f.call();"),
        ("a map filled later", "let m = #{}; m.a = pw0; m.a.supply.enable();"),
        ("a thrown value", "try { throw pw0; } catch (e) { e.supply.enable(); }"),
        ("the variables of the caller", "fn f() { d.supply.enable(); } let d = pw0; f!();"),
    ];
    for (way, text) in texts {
        let found = on_bench(text);
        let is_named = effects::risky(&found.calls).contains("devices.pw0.supply.enable");
        assert!(is_named || !unnamed(&found).is_empty(), "{way}: {found:?}");
    }
}

#[test]
fn a_function_in_a_map_is_followed_whatever_its_name() {
    let enable = "devices.pw0.supply.enable";
    let texts = [
        ("a name of the language", "let m = #{ open: |d| d.supply.enable() }; m.open(pw0);", enable),
        ("a name that only prints", "let m = #{ d: pw0, log: || this.d.supply.enable() }; m.log();", enable),
        ("a function that gives the device", "let m = #{ value: || pw0 }; m.value().supply.enable();", enable),
        (
            "a name of an own function",
            "fn start(d) { } let m = #{ start: |d| d.supply.enable() }; m.start(pw0);",
            enable,
        ),
        (
            "a variable that was an area",
            "let x = pw0.supply; x = #{ enable: |d| d.meter.reset_totals() }; x.enable(pw0);",
            "devices.pw0.meter.reset_totals",
        ),
        (
            "an own function as a value",
            "fn start(d) { d.supply.enable(); } start(1); let f = start; f.call(pw0);",
            enable,
        ),
    ];
    for (way, text, path) in texts {
        assert!(lists(text, path), "{way}: {:?}", on_bench(text));
    }
}

#[test]
fn a_list_that_was_an_area_keeps_what_it_gets() {
    let text = "let x = capture; x = []; x.append([pw0]); x[0].supply.enable();";
    assert!(lists(text, "devices.pw0.supply.enable"), "{:?}", on_bench(text));
}

#[test]
fn a_name_nothing_has_is_listed_and_told() {
    let texts = [
        ("a call", "pw9.supply.enable();"),
        ("a call no device here has", "pw9.launch();"),
        ("through a variable", "let d = pw9; d.supply.enable();"),
        ("as an argument", "fn on(d) { d.launch(); } on(pw9);"),
        ("in a closure", "let f = || pw9.launch(); f.call();"),
        ("a write", "pw9.level = 1;"),
        ("made in another function", "fn f() { let pw9 = 1; } f(); pw9.launch();"),
        ("made in a block", "if true { let pw9 = 1; } pw9.launch();"),
        ("made later", "pw9.launch(); let pw9 = 1;"),
        ("written before", "fn f() { 1 } f!(); pw9.a = 1; pw9.launch();"),
    ];
    for (way, text) in texts {
        let found = on_bench(text);
        let calls = unnamed(&found);
        assert!(calls.iter().any(|call| call.effects == Effects::DESTRUCTIVE), "{way}: {found:?}");
        assert!(
            found.findings.iter().any(|noted| noted.message.contains("`pw9` is no variable")),
            "{way}: {found:?}"
        );
    }
    let read = on_bench("print(pw9.level);");
    let calls = unnamed(&read);
    assert!(!calls.is_empty() && calls.iter().all(|call| call.effects.is_read()), "it only reads: {read:?}");
}

#[test]
fn a_part_a_device_does_not_have_yet_is_listed() {
    let found = on_bench("let d = pw0; d.booster.enable();");
    assert!(!unnamed(&found).is_empty(), "the device may have it at the run: {found:?}");
}

#[test]
fn a_function_that_changes_the_elements_of_a_property_writes_it() {
    for text in [
        "pw0.vio.level.for_each(|| { this = 0; });",
        "pw0.vio.level.map(|| { this += 1; });",
        "let n = 1; pw0.vio.level.filter(|| { this = n; true });",
        "fn zero() { this = 0; } pw0.vio.level.for_each(|| this.zero());",
    ] {
        assert!(lists(text, "devices.pw0.vio.level"), "{text}: {:?}", on_bench(text));
    }
    let text = "print(pw0.vio.level.map(|x| x + 1));";
    assert_eq!(named(&on_bench(text)), [("devices.pw0.vio.level", true)], "{text}");
}

#[test]
fn many_reads_leave_room_for_a_call_that_does_more() {
    let text = format!("let v = pw0.vio;\n{}pw0.supply.enable();", "v.level;\n".repeat(4_200));
    assert!(lists(&text, "devices.pw0.supply.enable"), "the call after the reads is listed");
}

#[test]
fn a_function_only_its_own_kind_calls_is_listed() {
    for text in [
        "fn a(d) { d.supply.enable(); a(d); }",
        "fn a(d) { b(d); } fn b(d) { d.supply.enable(); a(d); }",
    ] {
        assert_eq!(unnamed(&on_bench(text)).len(), 1, "{text}: {:?}", on_bench(text));
    }
}

#[test]
fn a_map_with_a_device_and_a_list_has_no_unnamed_call() {
    let text = "fn start() { this.dev.supply.enable(); this.seen.push(1); } let m = #{ dev: pw0, seen: [] }; m.start(); m.seen.push(2);";
    let found = on_bench(text);
    assert!(unnamed(&found).is_empty(), "all of it is known: {found:?}");
}

#[test]
fn a_command_on_a_part_of_a_map_adds_no_unknown_path() {
    for text in [
        "let m = #{ dev: pw0 }; m.dev.supply.enable(); m.dev.supply.enable();",
        "let m = #{ dev: pw0 }; enable(m.dev.supply); m.dev.supply.enable();",
    ] {
        let found = on_bench(text);
        assert!(unnamed(&found).is_empty(), "{text}: all of it is known: {found:?}");
        assert!(lists(text, "devices.pw0.supply.enable"), "{text}: {found:?}");
    }
}

#[test]
fn an_element_no_script_reaches_is_an_error() {
    for text in ["pw0.counted[1].open();", "pw0.vio[1].level = q(\"1 V\");", "print(session[1]);"] {
        let found = on_arrays(text);
        let errors = found.findings.iter().filter(|noted| noted.message.contains("[1]` names no command")).count();
        assert_eq!(errors, 1, "{text}: {found:?}");
    }
    let held = on_arrays("let all = pw0.counted; all[1].open();");
    assert_eq!(unnamed(&held).len(), 1, "it is listed without a path: {held:?}");
}

#[test]
fn an_element_of_an_array_of_values_is_listed() {
    let texts = [
        ("a write", "pw0.levels[1] = q(\"1 V\");", "devices.pw0.levels[1]"),
        ("a change in its place", "pw0.levels[1] += q(\"1 V\");", "devices.pw0.levels[1]"),
        ("a computed index", "let i = 0; pw0.levels[i + 1] = q(\"1 V\");", "devices.pw0.levels[*]"),
        ("through a variable", "let all = pw0.levels; all[1] = q(\"1 V\");", "devices.pw0.levels[1]"),
        ("in a function", "fn set_to(d) { d.levels[2] = q(\"1 V\"); } set_to(pw0);", "devices.pw0.levels[2]"),
    ];
    for (way, text, path) in texts {
        let found = on_arrays(text);
        assert!(effects::risky(&found.calls).contains(path), "{way}: {found:?}");
    }
    for text in ["print(pw0.levels[1]);", "let v = pw0.levels[1];"] {
        let found = on_arrays(text);
        assert_eq!(named(&found), [("devices.pw0.levels[1]", true)], "{text}: {found:?}");
    }
    let opened = on_arrays("let rx = pw0.logs[1].open();");
    let paths: Vec<_> = named(&opened).into_iter().map(|(path, _)| path).collect();
    assert_eq!(paths, ["devices.pw0.logs[1]"], "a stream is listed where it is opened: {opened:?}");
}

#[test]
fn a_write_to_an_element_of_an_unknown_list_is_listed() {
    let found = on_bench("fn never(list) { list[0] = 1; }");
    assert_eq!(unnamed(&found).len(), 1, "it may be an array of a device: {found:?}");
}

#[test]
fn a_device_by_its_area_is_listed_and_no_error_when_it_is_missing() {
    assert!(lists("devices.pw0.supply.enable();", "devices.pw0.supply.enable"), "the same device");
    assert!(lists("devices[\"pw0\"].supply.enable();", "devices.pw0.supply.enable"), "and in brackets");
    for text in [
        "devices.pw9.launch();",
        "devices[\"bench-left\"].launch();",
        "let d = devices.pw9; d.launch();",
        "devices.pw9.level = 1;",
        "let all = devices; all.pw9.launch();",
    ] {
        let found = on_bench(text);
        assert!(check::first_error(&found).is_none(), "{text}: it may connect before the run: {found:?}");
        assert!(unnamed(&found).iter().any(|call| call.effects == Effects::DESTRUCTIVE), "{text}: {found:?}");
        assert!(found.findings.iter().any(|noted| noted.message.contains("is connected")), "{text}: {found:?}");
    }
    let read = on_bench("print(devices.pw9.level);");
    assert!(unnamed(&read).iter().all(|call| call.effects.is_read()), "it only reads: {read:?}");
}

#[test]
fn a_shadowed_role_is_told_and_no_error() {
    let found = on_bench("let pw0 = 1;");
    assert_eq!(found.findings.len(), 1, "{found:?}");
    assert!(check::first_error(&found).is_none(), "the script's own name wins: {found:?}");
}

#[test]
fn a_text_at_the_size_limit_is_checked_in_time() {
    let line = "d = [d, pw0]; m.a = d; m.f = |x| x.supply.enable(); d.push(m); m.f(d);\n";
    let mut long = String::from("let d = pw0; let m = #{};\n");
    // each closure is a function, and a text has at most 256
    (0..200).for_each(|_| long.push_str(line));
    while long.len() + 40 < TEXT_LEN {
        long.push_str("d.supply.enable(); m.a = d[0];\n");
    }
    let from = Instant::now();
    let found = on_bench(&long);
    assert!(from.elapsed() < CHECK_MAX, "it took {:?}", from.elapsed());
    let list = effects::risky(&found.calls);
    assert!(list.contains(effects::MORE), "more calls than a report shows: {}", found.calls.len());
}

#[test]
fn a_wait_of_the_language_is_a_read() {
    let in_function = format!(r#"fn f(track) {{ track.next(q("1 s")) }} let t = {TRACK}; f(t);"#);
    let as_function = format!(r#"let t = {TRACK}; next(t, q("1 s"));"#);
    let texts = [
        (r#"session.wait_error("uart", q("60 s"));"#, "session.wait_error"),
        (r#"let s = session; s.wait_error("uart", q("60 s"));"#, "session.wait_error"),
        (&in_function, "capture.wait_item"),
        (&as_function, "capture.wait_item"),
    ];
    for (text, path) in texts {
        let found = on_bench(text);
        assert_eq!(named(&found), [(path, true)], "{text}: {found:?}");
        assert!(unnamed(&found).is_empty(), "{text}: it is named: {found:?}");
    }
    let hidden = on_bench("let f = Fn(\"wait_error\"); f.call(session, \"uart\", q(\"1 s\"));");
    assert!(!unnamed(&hidden).is_empty(), "a wait by its name in a text: {hidden:?}");
}

#[test]
fn the_next_block_of_made_samples_reads_nothing() {
    for text in ["random(5).next(8);", "let output = pulse_width(4); output.next([0.5]);"] {
        let found = on_bench(text);
        assert!(found.calls.is_empty(), "{text}: {found:?}");
    }
}

#[test]
fn the_next_item_of_a_stream_adds_nothing_to_its_opening() {
    for text in [
        "let rx = pw0.pd_log.open(); rx.next(q(\"1 s\")); rx.next();",
        "pw0.pd_log.open().next(q(\"1 s\"));",
    ] {
        let found = on_bench(text);
        let paths: Vec<_> = named(&found).into_iter().map(|(path, _)| path).collect();
        assert_eq!(paths, ["devices.pw0.pd_log"], "{text}: {found:?}");
    }
}

/// Pairs of functions with one name in a text: enough that no order the engine may keep them in hides a missing one.
const TWINS: usize = 24;

/// A text that calls `TWINS` functions, each written for a number as `for_number` and for a text as `for_text`. The
/// call of the first stands on line 1, and so on.
fn twins(call: &str, for_number: &str, for_text: &str) -> String {
    let calls = (0..TWINS).map(|twin| format!("{}\n", call.replace('#', &twin.to_string())));
    let made = (0..TWINS).map(|twin| format!("fn int.of{twin}() {{ {for_number} }}\nfn string.of{twin}() {{ {for_text} }}\n"));
    calls.chain(made).collect()
}

#[test]
fn what_each_function_of_one_name_gives_back_is_listed() {
    for (for_number, for_text) in [("pw0", "1"), ("1", "pw0"), ("pw0", "return 1;")] {
        let text = twins("let one = 1; one.of#().supply.enable();", for_number, for_text);
        let found = on_bench(&text);
        let is_it = |call: &&Named| call.path.as_deref() == Some("devices.pw0.supply.enable");
        let lines: Vec<_> = found.calls.iter().filter(is_it).map(|call| call.at.line as usize).collect();
        assert_eq!(lines, (1..=TWINS).collect::<Vec<_>>(), "`{for_number}` and `{for_text}`: each call is listed");
    }
}

#[test]
fn what_each_function_of_one_name_does_is_listed() {
    let text = twins("let one = 1; one.of#();", "pw0.supply.enable();", "pw0.supply.disable();");
    let found = on_bench(&text);
    for path in ["devices.pw0.supply.enable", "devices.pw0.supply.disable"] {
        let count = found.calls.iter().filter(|call| call.path.as_deref() == Some(path)).count();
        assert_eq!(count, TWINS, "{path}: {found:?}");
    }
}

/// `count` functions of one name, each with a body and a parameter of its own.
fn one_name(count: usize) -> String {
    // each for a type of its own, which is a name the language does not ask about
    let made = |number: usize| format!("fn T{number}.f(a{number}) {{ if a{number} == 1 {{ this }} else {{ {number} }} }}\n");
    (0..count).map(made).collect()
}

/// `start`, then `line` as often as a text may hold it.
fn filled(start: String, line: &str) -> String {
    let count = (TEXT_LEN - start.len()) / line.len();
    start + line.repeat(count).as_str()
}

/// Whether the check of `found` gave up, so the text cannot run and its list says that it may do anything.
fn is_refused(found: &Checked) -> bool {
    let says_why = |noted: &sw_script::Noted| noted.message.contains("too long to check");
    let is_refused = check::first_error(found).is_some_and(says_why);
    assert!(!is_refused || !unnamed(found).is_empty(), "nothing is known of what it does: {:?}", found.calls);
    is_refused
}

#[test]
fn many_functions_of_one_name_are_looked_at_once() {
    let text = filled(format!("let d = pw0;\n{}", one_name(200)), "d.f(d).supply.enable();\n");
    let from = Instant::now();
    let found = on_bench(&text);
    assert!(from.elapsed() < CHECK_MAX, "it took {:?}", from.elapsed());
    assert!(!is_refused(&found), "it takes about the steps of as many functions with names of their own");
    let lines = found.calls.iter().filter(|call| call.path.as_deref() == Some("devices.pw0.supply.enable")).count();
    assert!(lines > 1_000, "each call is listed: {lines}");
}

#[test]
fn a_text_that_takes_too_many_steps_is_refused() {
    // each line hands a function to a method, which may call any of the 250 functions with what the list holds
    let functions: String = (0..250).map(|number| format!("fn f{number}(a, b) {{ 1 }}\n")).collect();
    let text = filled(format!("let l = [pw0]; let g = || this = 1; {functions}"), "l.map(g);\n");
    let from = Instant::now();
    let found = on_bench(&text);
    assert!(from.elapsed() < CHECK_MAX, "it took {:?}", from.elapsed());
    assert!(is_refused(&found), "found {} calls and {} findings", found.calls.len(), found.findings.len());
}

/// The API loaded in a slot of a device is reached by its path, as the device's own (DEV-40).
#[test]
fn a_call_to_a_loaded_module_is_listed_under_its_slot() {
    let texts = [
        "pw0.ext.left.vio.level = q(\"1 V\");",
        "let left = pw0.ext.left; left.vio.level = q(\"1 V\");",
        "fn on(d) { d.ext.left.vio.level = q(\"1 V\"); } on(pw0);",
    ];
    for text in texts {
        let found = on_slots(text);
        assert_eq!(named(&found), [("devices.pw0.ext.left.vio.level", false)], "{text}: {found:?}");
    }
}
