//! What a program does with commands, streams, quantities and its end.

use crate::{TRACK, printed, run};
use std::sync::Arc;
use sw_script::{Args, FakeHost, FaultKind, HostError, Op, Table, Value, fake_table};
use wire_weaver::ww_self::{ApiItemKindOwned, Multiplicity, PropertyAccess, TypeOwned};

#[test]
fn commands_are_called_by_path_also_inside_a_function() {
    let host = Arc::new(FakeHost::default());
    run(r#"fn again() { session.history.undo(); } again(); session.new("bench");"#, &host).expect("it runs");
    let calls = host.calls();
    let paths: Vec<_> = calls.iter().map(|call| call.path.as_str()).collect();
    assert_eq!(paths, ["session.history.undo", "session.new"]);
    assert_eq!(calls[1].op, Op::Call(Args::Positional(vec![Value::Text("bench".to_owned())])));
}

/// The app's own table with the device `pw0`, which has an array of the property `leds`.
fn with_leds() -> Table {
    let mut table = fake_table();
    let list = table.command("session.list").expect("a method");
    let mut leds = (*list.item).clone();
    leds.ident = "leds".to_owned();
    leds.multiplicity = Multiplicity::Array { index_type_idx: None };
    leds.kind = ApiItemKindOwned::Property {
        ty: TypeOwned::Bool,
        access: PropertyAccess::ReadWrite { observe: false },
        write_err_ty: None,
        errors: None,
        batched: None,
    };
    let mut model = (*list.model).clone();
    model.root.items = vec![leds];
    table.add("devices.pw0.", &[7], &Arc::new(model));
    table
}

#[test]
fn an_element_of_an_array_of_a_property_is_read_and_written() {
    let host = Arc::new(FakeHost::new(with_leds()));
    host.answer("devices.pw0.leds[2]", Ok(Value::Flag(true)));
    run("print(pw0.leds[2]); pw0.leds[1] = true; let all = pw0.leds; all[0] = false;", &host).expect("it runs");
    assert_eq!(host.lines(), ["true"], "its value, not the command");
    let calls: Vec<_> = host.calls().into_iter().map(|call| (call.path, call.op)).collect();
    let write = |index: u32, on| (format!("devices.pw0.leds[{index}]"), Op::Write(Value::Flag(on)));
    let read = ("devices.pw0.leds[2]".to_owned(), Op::Read);
    assert_eq!(calls, [read, write(1, true), write(0, false)], "the array itself is never written");
}

#[test]
fn a_variable_wins_over_a_device_of_its_name() {
    let host = Arc::new(FakeHost::new(with_leds()));
    run("let pw0 = 5; let f = || pw0 += 1; f.call(); if true { pw0 += 1; } print(pw0);", &host).expect("it runs");
    assert_eq!(host.lines(), ["7"]);
    assert!(host.calls().is_empty(), "no command is meant");
}

#[test]
fn arguments_go_by_name_from_a_map() {
    let host = Arc::new(FakeHost::default());
    run(r#"session.new(#{ name: "bench" });"#, &host).expect("it runs");
    let named = Args::Named(vec![("name".to_owned(), Value::Text("bench".to_owned()))]);
    assert_eq!(host.calls()[0].op, Op::Call(named));
}

#[test]
fn an_error_of_a_command_has_its_line_and_can_be_caught() {
    let refused = || Err(HostError::Failed("the person said no".to_owned()));
    let host = Arc::new(FakeHost::default());
    host.answer("session.history.undo", refused());
    let fault = run("let a = 1;\nsession.history.undo();", &host).expect_err("the command failed");
    assert_eq!(fault.kind, FaultKind::Script);
    assert_eq!(fault.message, "the person said no");
    assert_eq!(fault.at.expect("it has a place").line, 2);

    host.answer("session.history.undo", refused());
    run("try { session.history.undo(); } catch (why) { print(why); }", &host).expect("it catches it");
    assert_eq!(host.lines(), ["the person said no"]);
}

#[test]
fn a_stop_in_a_command_cannot_be_caught() {
    let host = Arc::new(FakeHost::default());
    host.answer("session.history.undo", Err(HostError::Stopped));
    let text = r#"on_end(|| print("off")); try { session.history.undo(); } catch { } print("went on");"#;
    assert_eq!(run(text, &host).expect_err("it is stopped").kind, FaultKind::Stopped);
    assert_eq!(host.lines(), ["off"]);
}

#[test]
fn a_name_that_is_no_command_is_an_error() {
    let host = Arc::new(FakeHost::default());
    let fault = run("session.past.undo();", &host).expect_err("there is none");
    assert!(fault.message.contains("session.past"), "{fault:?}");
    assert!(host.calls().is_empty());
}

#[test]
fn quantities_add_and_compare_in_any_prefix() {
    let text = r#"print(q("3.3 V") + q("200 mV")); print(q("1 V") > q("999 mV")); print(q("1 V") == q("1000 mV"));"#;
    let lines = printed(text);
    assert_eq!(lines, ["3.5 V", "true", "true"]);
}

#[test]
fn a_sum_has_no_float_error() {
    assert_eq!(
        printed(r#"print(q("0.1 V") + q("0.2 V")); print(q("0.3 V") == q("0.1 V") + q("200 mV"));"#),
        ["0.3 V", "true"]
    );
}

#[test]
fn quantities_of_two_dimensions_do_not_add() {
    let host = Arc::new(FakeHost::default());
    for text in [r#"q("1 V") + q("1 A")"#, r#"q("1 V") < q("1 s")"#, r#"q("fast")"#] {
        run(text, &host).expect_err(text);
    }
}

#[test]
fn time_moves_with_a_sleep() {
    let text = r#"let from = now(); sleep(q("250 ms")); let took = now() - from; print(took == q("0.25 s"));"#;
    assert_eq!(printed(text), ["true"]);
}

#[test]
fn a_cleanup_sees_what_it_captured_and_runs_after_an_error() {
    let host = Arc::new(FakeHost::default());
    let fault = run(r#"let rail = "5 V"; on_end(|| print(rail)); throw "broken";"#, &host).expect_err("it threw");
    assert_eq!(fault.message, "broken");
    assert_eq!(host.lines(), ["5 V"]);
}

#[test]
fn progress_is_told() {
    let host = Arc::new(FakeHost::default());
    run("progress(3, 10);", &host).expect("it runs");
    let told = host.progress_said().expect("it said so");
    assert_eq!((told.done.get(), told.of.get()), (3, 10));
}

#[test]
fn an_error_says_the_values_it_met() {
    let said = |text: &str| run(text, &Arc::new(FakeHost::default())).expect_err(text).message;
    assert_eq!(said("let list = [1, 2, 3]; list[7]"), "index 7 of a list with 3");
    assert_eq!(said("let text = \"abc\"; text[7]"), "index 7 of a text with 3 characters");
    assert!(said("let map = #{ a: 1 }; map.level").contains("level"), "it names the property");
    assert!(said("missing(1)").contains("missing"), "it names the function");
}

fn map<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Map(fields.map(|(name, value)| (name.to_owned(), value)).into())
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// The track `number` as an answer names it: its run is a map, and its own id a text, as it is past 2^53.
fn track(number: u64) -> Value {
    let run = map([
        ("record", Value::Bytes(vec![0xEC; 16])),
        ("nonce", Value::Integer(506_381_209_866_536_711)),
    ]);
    map([("run", run), ("track", text(&(10_494_662_206_438_248_770 + number).to_string()))])
}

/// An answer of `capture.wait_item`: an item at `at` with the line `line` and the line errors `errors`.
fn item(at: &str, line: &str, errors: &str) -> Value {
    let place = map([("track", track(2)), ("at", text(at)), ("nth", Value::Integer(0))]);
    let field = map([("name", text("line errors")), ("value", text(errors))]);
    let view = map([
        ("item", place),
        ("at", text(at)),
        ("end", Value::Unit),
        ("line", text(line)),
        ("fields", Value::List(vec![field])),
    ]);
    map([("Item", view)])
}

fn timed_out(until: &str) -> Value {
    map([("TimedOut", map([("until", text(until))]))])
}

/// The field `name` of what each `capture.wait_item` of `host` asked for.
fn asked(host: &FakeHost, name: &str) -> Vec<Value> {
    let fields = |value: &Value| {
        if let Value::Map(fields) = value {
            fields.clone()
        } else {
            Vec::new()
        }
    };
    let find = |fields: Vec<(String, Value)>, name: &str| fields.into_iter().find(|(field, _)| field == name).map(|(_, value)| value);
    let waits = host.calls().into_iter().filter(|call| call.path == "capture.wait_item");
    let specs = waits.filter_map(|call| {
        if let Op::Call(Args::Named(args)) = call.op {
            find(args, "wait")
        } else {
            None
        }
    });
    specs.filter_map(|spec| find(fields(&spec), name)).collect()
}

/// The next item of a track, for at most `at_most`.
fn next(at_most: &str) -> String {
    format!("track.next(q(\"{at_most}\"))")
}

#[test]
fn a_track_gives_its_next_item_and_goes_on_after_it() {
    let host = Arc::new(FakeHost::default());
    for answer in [
        item("1.5 s", "first", ""),
        timed_out("61 s"),
        item("62 s", "second", ""),
        timed_out("70 s"),
    ] {
        host.answer("capture.wait_item", Ok(answer));
    }
    let script = format!(
        "let track = #{{ track: {TRACK} }}; let one = {}; print(one.text); print(one.start);
        print({}.text); print({} == ());",
        next("1 s"),
        next("120 s"),
        next("1 s")
    );
    run(&script, &host).expect("it runs");
    assert_eq!(host.lines(), ["first", "1.5 s", "second", "true"]);
    let after = asked(&host, "after");
    assert_eq!(after.len(), 4, "a long wait asks twice: {after:?}");
    assert_eq!(after[2], text("61 s"), "it goes on where the first ask ended");
    let Value::Quantity(at_most) = &asked(&host, "at_most")[1] else {
        panic!("a time")
    };
    assert!((at_most.to_f64() - 60.0).abs() < 1e-9, "one ask is at most a minute: {at_most}");
}

#[test]
fn a_stop_ends_a_wait_for_an_item() {
    let host = Arc::new(FakeHost::default());
    host.answer("capture.wait_item", Err(HostError::Stopped));
    let script = format!("let track = {TRACK}; try {{ {}; }} catch {{ }} print(\"went on\");", next("1 h"));
    assert_eq!(run(&script, &host).expect_err("it is stopped").kind, FaultKind::Stopped);
    assert!(host.lines().is_empty(), "nothing ran after it");
}

#[test]
fn an_ended_track_gives_nothing() {
    let host = Arc::new(FakeHost::default());
    host.answer("capture.wait_item", Ok(text("Ended")));
    run(&format!("let track = {TRACK}; print({} == ());", next("1 h")), &host).expect("it runs");
    assert_eq!(host.lines(), ["true"]);
}

/// Answers `capture.tracks` with one track of `pw0.uart[0]`.
fn one_uart(host: &FakeHost) {
    uarts(host, &[2]);
}

/// Answers `capture.tracks` with the tracks `numbers` of `pw0.uart[0]`.
fn uarts(host: &FakeHost, numbers: &[u64]) {
    let info = |number: &u64| {
        map([
            ("track", track(*number)),
            ("source", map([("role", text("pw0")), ("path", text("uart[0]"))])),
            ("name", text("rx")),
            ("kind", text("Spans")),
        ])
    };
    let tracks = numbers.iter().map(info).collect();
    host.answer("capture.tracks", Ok(map([("tracks", Value::List(tracks)), ("next", Value::Unit)])));
}

/// An answer of `capture.items`: `items` as [item] makes them.
fn page(items: Vec<Value>) -> Value {
    let view = |item| {
        let Value::Map(fields) = item else { panic!("an item") };
        fields.into_iter().next().expect("its view").1
    };
    map([("items", Value::List(items.into_iter().map(view).collect())), ("next", Value::Unit)])
}

#[test]
fn an_error_that_starts_with_an_item_of_another_track_is_found() {
    let host = Arc::new(FakeHost::default());
    uarts(&host, &[2, 3]);
    // an item of track 2, which is named first
    host.answer("capture.wait_item", Ok(item("1 s", "raw", "")));
    host.answer("capture.items", Ok(page(Vec::new())));
    host.answer("capture.items", Ok(page(vec![item("1 s", "he?lo", "framing")])));
    run(r#"print(session.wait_error("uart", q("60 s")).text);"#, &host).expect("it runs");
    assert_eq!(host.lines(), ["he?lo"]);
    let asked = host.calls().into_iter().filter(|call| call.path == "capture.items").count();
    assert_eq!(asked, 2, "after the item on its track, then on the other");
}

#[test]
fn a_wait_for_an_error_passes_over_items_without_one() {
    let host = Arc::new(FakeHost::default());
    one_uart(&host);
    for answer in [item("1 s", "hello", ""), item("2 s", "he?lo", "framing")] {
        host.answer("capture.wait_item", Ok(answer));
    }
    let script = r#"let error = session.wait_error("uart", q("60 s")); print(error.text); print(error.start - q("1 s"));"#;
    run(script, &host).expect("it runs");
    assert_eq!(host.lines(), ["he?lo", "1 s"]);
}

#[test]
fn a_wait_for_an_error_of_nothing_known_says_so() {
    let host = Arc::new(FakeHost::default());
    one_uart(&host);
    let fault = run(r#"session.wait_error("spi", q("60 s"));"#, &host).expect_err("no track is of it");
    assert!(fault.message.contains("spi"), "it names it: {fault:?}");
}
