//! What the check of a text finds without running it.

use crate::TRACK;
use std::sync::{Arc, LazyLock};
use sw_mock_portwright::MockPortwright;
use sw_script::{Checked, Language, Table, check, effects, fake_table};
use sw_script_api::{ScriptUse, Severity};
use sw_script_rhai::Rhai;
use wire_weaver::ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelLocationOwned, Multiplicity};

/// The commands of the app with Portwright as `pw0`, which has a `set_level(level)` in volts and a `supply` with
/// `enable()` and `disable()` more than the real one.
pub static BENCH: LazyLock<Table> = LazyLock::new(|| {
    let mock = MockPortwright::start();
    let mut model = (*mock.api().api().expect("the mock has a model")).clone();
    let level = item(&mut model, "level", "target").clone();
    let ApiItemKindOwned::Property { ty: volt, .. } = level.kind else {
        panic!("`vio.level` is a property")
    };
    let mut set_level = item(&mut model, "route_usb", "pullups").clone();
    let ApiItemKindOwned::Method { args, .. } = &mut set_level.kind else {
        panic!("`sbu.route_usb` is a method")
    };
    args[0].ident = "level".to_owned();
    args[0].ty = volt;
    set_level.ident = "set_level".to_owned();
    set_level.id.0 = 900;
    model.root.items.push(set_level);
    // the header is the supply
    let enable = item(&mut model, "release_io", "relay");
    enable.ident = "enable".to_owned();
    let mut disable = enable.clone();
    disable.ident = "disable".to_owned();
    disable.id.0 = 901;
    level_of(&mut model, "relay").push(disable);
    let header = model.root.items.iter_mut().find(|item| item.ident == "header");
    header.expect("the dongle has a header").ident = "supply".to_owned();

    let mut table = fake_table();
    table.add("devices.pw0.", &[], &Arc::new(model));
    table
});

/// The items of the level of `model` that has one called `with`.
fn level_of<'m>(model: &'m mut ApiBundleOwned, with: &str) -> &'m mut Vec<ApiItemOwned> {
    let levels = model.traits.iter_mut().filter_map(|level| match level {
        ApiLevelLocationOwned::InLine { level, .. } => Some(&mut level.items),
        _ => None,
    });
    let mut levels = levels.filter(|items| items.iter().any(|item| item.ident == with));
    levels.next().expect("the dongle has such a level")
}

/// The item `name` of the level of `model` that also has one called `beside`.
fn item<'m>(model: &'m mut ApiBundleOwned, name: &str, beside: &str) -> &'m mut ApiItemOwned {
    level_of(model, beside).iter_mut().find(|item| item.ident == name).expect("the level has it")
}

fn checked(text: &str, used_as: ScriptUse) -> Checked {
    Rhai.check(text, used_as, &fake_table())
}

/// What the check of the program `text` finds with the dongle there.
pub fn on_bench(text: &str) -> Checked {
    Rhai.check(text, ScriptUse::Program, &BENCH)
}

/// The commands of the app with Portwright as `pw0`, whose `levels` are an array of a property and whose `logs` are one
/// of a stream. Its `counted` are an array of a stream function, whose elements no script reaches.
static ARRAYS: LazyLock<Table> = LazyLock::new(|| {
    let mock = MockPortwright::start();
    let mut model = (*mock.api().api().expect("the mock has a model")).clone();
    let level = item(&mut model, "level", "target").clone();
    let pd_log = model.root.items.iter().find(|item| item.ident == "pd_log").expect("the dongle has a log").clone();
    let ApiItemKindOwned::StreamFn { ty, .. } = &pd_log.kind else {
        panic!("`pd_log` is counted, so it is a stream function")
    };
    let mut log = pd_log.clone();
    log.kind = ApiItemKindOwned::Stream { ty: ty.clone(), is_up: true };
    for (id, name, mut item) in [(902, "levels", level), (903, "logs", log), (904, "counted", pd_log)] {
        item.id.0 = id;
        item.ident = name.to_owned();
        item.multiplicity = Multiplicity::Array { index_type_idx: None };
        model.root.items.push(item);
    }
    let mut table = fake_table();
    table.add("devices.pw0.", &[], &Arc::new(model));
    table
});

/// What the check of the program `text` finds with a device that has arrays of values.
pub fn on_arrays(text: &str) -> Checked {
    Rhai.check(text, ScriptUse::Program, &ARRAYS)
}

/// The commands of the app with Portwright as `pw0`, which has another one loaded in the slot `left` of its slots `ext`.
static SLOTS: LazyLock<Table> = LazyLock::new(|| {
    let mock = MockPortwright::start();
    let model = mock.api().api().expect("the mock has a model");
    let mut table = fake_table();
    table.add("devices.pw0.", &[], &model);
    table.add("devices.pw0.ext.left.", &[], &model);
    table
});

/// What the check of the program `text` finds with a device that has an API loaded in a slot.
pub fn on_slots(text: &str) -> Checked {
    Rhai.check(text, ScriptUse::Program, &SLOTS)
}

/// The errors of the program `text`.
fn errors(text: &str) -> Vec<String> {
    said(text, Severity::Error)
}

/// The warnings of the program `text`.
fn warnings(text: &str) -> Vec<String> {
    said(text, Severity::Warning)
}

fn said(text: &str, severity: Severity) -> Vec<String> {
    let found = on_bench(text).findings.into_iter().filter(|noted| noted.severity == severity);
    found.map(|noted| noted.message).collect()
}

#[test]
fn a_call_is_named_with_its_line_wherever_it_stands() {
    let text = "fn undo() {\n    if true { session.history.undo(); }\n}\nundo();\non_end(|| session.new(\"a\"));";
    let found = checked(text, ScriptUse::Program);
    assert!(check::first_error(&found).is_none(), "{found:?}");
    let mut named: Vec<_> = found.calls.iter().map(|call| (call.path.clone().expect("it is named"), call.at.line)).collect();
    named.sort();
    assert_eq!(named, [("session.history.undo".to_owned(), 2), ("session.new".to_owned(), 5)]);
    assert!(found.has_on_end);
}

#[test]
fn a_wrong_name_and_a_wrong_text_are_errors_with_their_place() {
    for (text, line) in [("let a = 1;\nsession.past.undo();", 2), ("let a = 1;\nlet b = ;", 2)] {
        let found = checked(text, ScriptUse::Program);
        let error = check::first_error(&found).expect(text);
        assert_eq!(error.at.expect("it has a place").line, line, "{text}");
    }
}

#[test]
fn a_variable_with_a_name_of_the_app_is_told() {
    let texts = [
        "let session = 1;",
        "for session in 0..3 { }",
        "fn f(session) { }",
        "try { } catch (session) { }",
    ];
    for text in texts {
        assert!(errors(text).is_empty(), "{text}: the script's own name wins");
        assert_eq!(warnings(text).len(), 1, "{text}: {:?}", warnings(text));
    }
    assert_eq!(errors("session = 1;").len(), 1, "an area takes no value");
}

#[test]
fn every_command_of_the_app_can_be_written() {
    let table = fake_table();
    let paths = table.iter().map(|command| command.path.as_str()).filter(|path| !path.contains('['));
    let wrong: Vec<_> = paths
        .filter(|path| check::first_error(&Rhai.check(&format!("{path};"), ScriptUse::Program, &table)).is_some())
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_call_through_a_variable_is_listed_with_its_path() {
    let found = checked("let history = session.history; history.undo();", ScriptUse::Program);
    let named = effects::risky(&found.calls);
    assert_eq!(named.into_iter().collect::<Vec<_>>(), ["session.history.undo"], "{:?}", found.calls);
}

#[test]
fn an_analysis_and_a_decoder_need_their_function() {
    for used_as in [ScriptUse::Analysis, ScriptUse::Decoder] {
        assert!(check::first_error(&checked("let a = 1;", used_as)).is_some(), "{used_as:?}");
    }
    assert!(check::first_error(&checked("fn analyse(input, settings) { }", ScriptUse::Analysis)).is_none());
}

#[test]
fn an_analysis_may_use_the_name_of_a_device() {
    let mock = MockPortwright::start();
    let mut table = fake_table();
    for role in ["input", "chunk"] {
        table.add(&format!("devices.{role}."), &[], &mock.api().api().expect("the mock has a model"));
    }
    let texts = [
        ("fn analyse(input, settings) { let f = || input.plug; f.call(); input.plug }", ScriptUse::Analysis),
        ("fn feed(chunk, out) { let input = chunk.plug; input }", ScriptUse::Decoder),
    ];
    for (text, used_as) in texts {
        let mut found = Rhai.check(text, used_as, &table);
        check::common(text, used_as, &mut found);
        assert!(check::first_error(&found).is_none(), "{text}: it has no commands, so no such name: {found:?}");
    }
}

#[test]
fn a_number_without_its_unit_is_told_with_the_text_to_write() {
    let said = errors("pw0.set_level(3.3);");
    assert!(said.len() == 1 && said[0].contains("takes a voltage: write `q(\"3.3 V\")`"), "{said:?}");
    let said = errors("pw0.vio.level = 3;");
    assert!(said.len() == 1 && said[0].contains("`q(\"3 V\")`"), "a write of a property as well: {said:?}");
    assert_eq!(errors("pw0.set_level(q(\"3.3 V\"));"), Vec::<String>::new(), "the right text");
}

#[test]
fn another_quantity_is_told_with_both() {
    let said = errors("pw0.set_level(q(\"5 mA\"));");
    assert!(said.len() == 1 && said[0].contains("takes a voltage, this is a current"), "{said:?}");
}

#[test]
fn a_wrong_name_is_told_with_the_near_one() {
    let said = errors("pw0.set_leevl(q(\"3.3 V\"));");
    assert!(said.len() == 1, "{said:?}");
    assert!(said[0].contains("`pw0.set_leevl` names no command, did you mean `set_level`"), "{said:?}");
}

#[test]
fn a_wrong_count_of_arguments_is_told_with_the_right_ones() {
    let many = errors("pw0.set_level(q(\"1 V\"), 2);");
    assert!(many.len() == 1 && many[0].contains("too many arguments") && many[0].contains("`level`"), "{many:?}");
    let few = errors("pw0.set_level();");
    assert!(few.len() == 1 && few[0].contains("too few arguments") && few[0].contains("`level`"), "{few:?}");
}

#[test]
fn a_wrong_key_of_a_map_is_named() {
    let argument = errors("pw0.set_level(#{ leevl: q(\"1 V\") });");
    assert!(argument.len() == 1 && argument[0].contains("`leevl`"), "{argument:?}");
    let field = errors("pw0.plug.vbus_mode = #{ ForceOn: #{ max_volts: q(\"5 V\") } };");
    assert!(
        field.len() == 1 && field[0].contains("`max_volts`") && field[0].contains("`max_voltage`"),
        "{field:?}"
    );
    let variant = errors("pw0.plug.vbus_mode = #{ ForceUp: #{ max_voltage: q(\"5 V\") } };");
    assert!(
        variant.len() == 1 && variant[0].contains("`ForceUp`") && variant[0].contains("`ForceOn`"),
        "{variant:?}"
    );
}

#[test]
fn a_comparison_inside_a_bit_operator_is_told() {
    let said = warnings("let a = 3; if a & 1 != 0 { print(a); }");
    assert_eq!(said, ["this means `a & (1 != 0)`: write `(a & 1) != 0`"]);
    let said = warnings("let a = 3; if 0 != a & 1 { print(a); }");
    assert_eq!(said, ["this means `(0 != a) & 1`: write `0 != (a & 1)`"]);
    for right in ["(a & 1) != 0", "a > 1 & a < 5", "a & 1", "(a > 1) & true"] {
        let text = format!("let a = 3; print({right});");
        assert_eq!(warnings(&text), Vec::<String>::new(), "{right}");
    }
}

#[test]
fn a_change_of_a_copy_is_told() {
    let native = warnings("fn step() { push(this.rest, 1); } let m = #{ rest: [] }; m.step();");
    assert_eq!(native, ["`push` gets a copy: write `this.rest.push(..)`"]);
    let own = warnings("fn grow(list) { list.push(1); } fn step() { grow(this.rest); } let m = #{ rest: [] }; m.step();");
    assert!(own.len() == 1 && own[0].contains("`grow` gets a copy: write `this.rest.grow()`"), "{own:?}");
    let reads = warnings("fn size(list) { list.len() } let m = #{ rest: [] }; size(m.rest); m.rest.push(1);");
    assert_eq!(reads, Vec::<String>::new(), "a function that only reads may get a copy");
}

#[test]
fn a_word_that_is_not_there_is_told_in_the_words_of_the_app() {
    let texts = [
        ("fn call() { }", "call"),
        ("import \"a\" as a;", "import"),
        ("eval(\"1\");", "eval"),
    ];
    for (text, word) in texts {
        let said = errors(text);
        assert!(said.len() == 1 && said[0].starts_with(&format!("`{word}` is not there")), "{text}: {said:?}");
    }
}

#[test]
fn a_command_in_an_analysis_or_a_decoder_is_an_error() {
    let texts = [
        ("fn analyse(input, settings) { session.history.undo(); }", ScriptUse::Analysis),
        ("fn feed(chunk, out) { let h = session.history; h.undo(); }", ScriptUse::Decoder),
    ];
    for (text, used_as) in texts {
        let mut found = checked(text, used_as);
        check::common(text, used_as, &mut found);
        let error = check::first_error(&found).expect(text);
        assert!(error.message.contains("no commands"), "{text}: {error:?}");
        assert!(found.calls.is_empty(), "{text}: they reach none");
    }
}

#[test]
fn a_supply_left_on_is_told_with_what_switches_it_off() {
    let said = warnings("pw0.supply.enable();");
    assert!(
        said.len() == 1 && said[0].contains("`pw0.supply.enable`") && said[0].contains("pw0.supply.disable()"),
        "{said:?}"
    );
    let ended = warnings("on_end(|| pw0.supply.disable()); pw0.supply.enable();");
    assert_eq!(ended, Vec::<String>::new(), "the end switches it off");
}

#[test]
fn a_mistake_only_the_run_can_know_is_not_told() {
    let texts = [
        "let level = q(\"1 s\"); pw0.set_level(level);",
        "let level = 3.3; pw0.set_level(level);",
        "let m = #{ a: 1 }; print(m.b);",
    ];
    for text in texts {
        assert!(on_bench(text).findings.is_empty(), "{text}: {:?}", on_bench(text).findings);
    }
}

#[test]
fn right_texts_check_clean() {
    let texts = [
        r##"
on_end(|| { pw0.plug.vbus_mode = "ForceOff"; });
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
print(pw0.plug.vbus);
print(pw0.plug.vbus_mode.len());
"##,
        r#"fn again() { session.history.undo(); } again(); session.new("bench");"#,
        r##"session.new(#{ name: "bench" });"##,
        r#"let rail = "5 V"; on_end(|| print(rail)); throw "broken";"#,
        r#"for level in [1, 2, 3] { pw0.meter.window = q(`${level} ms`); sleep(q("1 ms")); }"#,
        r#"let list = []; list.push(1); print(list.filter(|x| x > 0).len());"#,
        "let supply = pw0.supply; on_end(|| supply.disable()); supply.enable();",
        "pw0.plug.usb_cycle(q(\"1 s\"), true); pw0.plug.vbus_pulse(q(\"1 ms\"));",
    ];
    for text in texts {
        assert!(on_bench(text).findings.is_empty(), "{text}: {:?}", on_bench(text).findings);
    }
    let decoder = r##"
fn start() { this.rest = blob(); }
fn feed(chunk, out) {
    this.rest += chunk.data;
    for line in this.rest.take_lines() {
        let body = line.sub_string(1, 4);
        out.put(chunk, body.split(",")[0], #{ ok: 3 == xor(body) });
    }
}"##;
    let found = checked(decoder, ScriptUse::Decoder);
    assert!(found.findings.is_empty() && found.calls.is_empty(), "{found:?}");
}

#[test]
fn a_wait_with_wrong_arguments_is_told() {
    let texts = [
        ("session.wait_error(\"uart\");", "`at_most` is missing"),
        ("session.wait_error(\"uart\", 60);", "takes a time: write `q(\"60 s\")`"),
        ("session.wait_error(\"uart\", \"60 s\");", "not a text"),
        ("session.wait_error(1, q(\"60 s\"));", "`role` takes a text"),
        ("t.next();", "`at_most` is missing"),
        ("t.next(5);", "takes a time: write `q(\"5 s\")`"),
        ("t.next(q(\"5 V\"));", "takes a time, this is a voltage"),
        ("t.next(q(\"5 s\"), 1);", "too many arguments"),
    ];
    for (text, part) in texts {
        let said = errors(&format!("let t = {TRACK}; {text}"));
        assert!(said.len() == 1 && said[0].contains(part), "{text}: {said:?}");
    }
}

#[test]
fn a_wait_that_is_right_checks_clean() {
    let texts = [
        r#"let error = session.wait_error("uart", q("60 s")); if error != () { print(error.text); }"#,
        r#"let page = capture.tracks(#{ tape: (), source: (), name: () }, (), 1); print(page.tracks[0].next(q("1 s")));"#,
        "let rx = pw0.pd_log.open(); print(rx.next());",
        "fn one(rx) { rx.next() } print(one(pw0.pd_log.open()));",
        "fn never(rx) { rx.next() }",
        "print(random(5).next(8)); print(random(5).next());",
        "let hiss = noise(7, 64, 16); print(hiss.next([1.0, 0.5]));",
        "let all = [low_pass(100.0, 1000.0, 0.0)]; print(all[0].next([1.0], 10, 5));",
        "fn one(output) { output.next([0.5]) } print(one(pulse_width(4)));",
        "let m = #{ next: |n| n + 1 }; print(m.next(5));",
        "let m = #{}; m.next = |n| n + 1; print(m.next(5));",
        "fn next(n) { n + 1 } print(next(5));",
    ];
    for text in texts {
        assert!(on_bench(text).findings.is_empty(), "{text}: {:?}", on_bench(text).findings);
    }
}
