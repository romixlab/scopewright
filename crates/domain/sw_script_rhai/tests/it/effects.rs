//! The list of what a text can reach: nothing it does is left out.

use crate::checks::on_bench;
use std::time::{Duration, Instant};
use sw_api_types::Effects;
use sw_script::{Checked, Named, effects};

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
fn a_shadowed_role_is_an_error() {
    let found = on_bench("let pw0 = 1;");
    assert_eq!(found.findings.len(), 1, "{found:?}");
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
    let texts = [
        (r#"session.wait_error("uart", q("60 s"));"#, "session.wait_error"),
        (r#"let s = session; s.wait_error("uart", q("60 s"));"#, "session.wait_error"),
        (r#"fn f(track) { track.next(q("1 s")) } let t = #{ run: 1, track: 2 }; f(t);"#, "capture.wait_item"),
        (r#"let t = #{ run: 1, track: 2 }; next(t, q("1 s"));"#, "capture.wait_item"),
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
