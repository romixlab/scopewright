//! What is offered at the places of a script, over the app's own commands.

use super::*;

/// The app's own table with its API once more as the device `pw0`.
fn table() -> Table {
    let mut table = crate::fake_table();
    let model = table.iter().next().expect("a command").model.clone();
    table.add("devices.pw0.", &[7, 0], &model);
    table
}

/// What is offered at the `^` in `text`.
fn offered(text: &str, used_as: ScriptUse) -> Offered {
    let before = &text[..text.find('^').expect("a mark")];
    let count = |count: usize| u32::try_from(count).expect("a short text");
    let at = TextPlace {
        line: count(before.matches('\n').count() + 1),
        column: count(before.rsplit('\n').next().unwrap_or_default().chars().count() + 1),
    };
    complete(&text.replace('^', ""), at, used_as, &table())
}

fn names_at(text: &str) -> Vec<String> {
    offered(text, ScriptUse::Program).entries.into_iter().map(|entry| entry.name).collect()
}

#[track_caller]
fn has(text: &str, name: &str) -> Completion {
    let found = offered(text, ScriptUse::Program);
    found
        .entries
        .iter()
        .find(|entry| entry.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("`{name}` at {text}: {found:?}"))
}

#[test]
fn a_path_is_completed_level_by_level() {
    assert_eq!(has("ses^", "session").kind, Offer::Area);
    assert_eq!(names_at("let a = 1;\nlet b = session.history.und^"), ["undo"], "only what starts so");
    let of_variable = offered("nothing.^", ScriptUse::Program).entries;
    assert!(of_variable.iter().all(|entry| entry.kind == Offer::Function), "a variable");
    let from = offered("let b = session.history.und^", ScriptUse::Program).from;
    assert_eq!(from, TextPlace { line: 1, column: 25 }, "the name replaces what is behind the dot");
}

#[test]
fn areas_come_before_commands_with_arguments_and_docs() {
    let found = offered("session.^", ScriptUse::Program).entries;
    let first_command = found.iter().position(|entry| matches!(entry.kind, Offer::Command(_))).expect("a command");
    assert!(first_command > 0, "there are areas");
    let is_sorted = |entries: &[Completion]| entries.is_sorted_by(|a, b| a.name <= b.name);
    assert!(found[..first_command].iter().all(|entry| entry.kind == Offer::Area), "areas first");
    let first_function = found.iter().position(|entry| entry.kind == Offer::Function).expect("the wait for an error");
    let of_app = is_sorted(&found[..first_command]) && is_sorted(&found[first_command..first_function]);
    assert!(of_app && is_sorted(&found[first_function..]), "by name");
    let new = has("session.^", "new");
    assert_eq!((new.takes.as_str(), new.kind), ("(name)", Offer::Command(CommandKind::Method)));
    let about = table().command("session.new").expect("a command").about();
    assert!(about.ends_with('.'), "a sentence: {about}");
    assert_eq!(new.summary, about);
}

#[test]
fn a_device_is_completed_by_its_role() {
    has("^", "pw0");
    has("devices.^", "pw0");
    for text in ["pw0.session.history.^", "devices.pw0.session.history.^"] {
        has(text, "undo");
    }
}

#[test]
fn the_keys_of_a_map_are_the_arguments() {
    let name = has("session.new(#{ ^", "name");
    assert_eq!((name.kind, name.takes.as_str()), (Offer::Key, "a text of at most 64 bytes"));
    assert_eq!(names_at("session.new(#{ na^"), ["name"]);
    assert!(names_at("session.new(#{ name: \"a\", ^").is_empty(), "it is written already");
    has("capture.value_at(#{ track: 1, ^", "at");
}

#[test]
fn a_quantity_is_offered_in_its_unit() {
    for text in ["capture.live([], ^", "capture.live(#{ every: ^", "pw0.capture.live([], ^"] {
        let every = has(text, "q(\"1 ms\")");
        assert_eq!(every.kind, Offer::Value, "{text}");
    }
    assert!(!names_at("capture.live(^").contains(&"q(\"1 ms\")".to_owned()), "the first argument is a list");
}

#[test]
fn an_enum_offers_its_variants_as_a_script_writes_them() {
    assert_eq!(has("view.mark(1, \"a\", ^", "\"Note\"").summary, "A plain mark.");
    assert_eq!(names_at("view.mark(1, \"a\", \"No^"), ["\"Note\""], "a text begun");
    has("view.mark(#{ kind: Bo^", "\"Bookmark\"");
    let settings = names_at("session.analyses.start(1, (), ^");
    assert!(settings.iter().any(|name| name.starts_with("#{ ")), "variants with fields: {settings:?}");
}

#[test]
fn each_use_has_its_own_functions() {
    for name in ["q", "sleep", "sleep_until", "print", "progress", "on_end"] {
        assert_eq!(has(&format!("{name}^"), name).kind, Offer::Function);
    }
    let names = |text: &str, used_as| offered(text, used_as).entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>();
    let analysis = names("^", ScriptUse::Analysis);
    assert!(
        ["q", "print", "track", "input.mean"].iter().all(|name| analysis.iter().any(|known| known == name)),
        "{analysis:?}"
    );
    assert!(!analysis.iter().any(|name| ["sleep", "session", "pw0"].contains(&name.as_str())), "{analysis:?}");
    assert!(names("^", ScriptUse::Decoder).contains(&"out.put".to_owned()), "a decoder writes items");
    assert_eq!(names("out.p^", ScriptUse::Decoder), ["put", "put"], "over one chunk, or from one to another");
    let of_variable = offered("session.^", ScriptUse::Decoder).entries;
    assert!(of_variable.iter().all(|entry| entry.kind == Offer::Function), "no commands");
}

#[test]
fn what_is_too_much_is_counted() {
    let mut table = Table::default();
    let model = crate::fake_table().iter().next().expect("a command").model.clone();
    for number in 0..OFFERED_MAX * 2 {
        table.add(&format!("devices.d{number}."), &[], &model);
    }
    let found = complete("d", TextPlace { line: 1, column: 2 }, ScriptUse::Program, &table);
    assert_eq!(found.entries.len(), OFFERED_MAX);
    assert!(found.more.get() > 0, "{:?}", found.more);
}

#[test]
fn a_comment_offers_nothing() {
    assert!(names_at("// ses^").is_empty());
    assert!(names_at("print(\"ses^").is_empty(), "nor does a text");
}

#[test]
fn a_role_that_is_no_word_is_offered_in_brackets() {
    let mut table = table();
    let model = table.iter().next().expect("a command").model.clone();
    table.add("devices.bench-left.", &[8, 0], &model);
    let offered = |text: &str| {
        let column = u32::try_from(text.len() + 1).expect("a short text");
        let found = complete(text, TextPlace { line: 1, column }, ScriptUse::Program, &table);
        found.entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>()
    };
    for text in ["ben", "dev"] {
        assert!(offered(text).contains(&"devices[\"bench-left\"]".to_owned()), "{text}: {:?}", offered(text));
    }
    assert_eq!(offered("devices.b"), Vec::<String>::new(), "Rhai reads `devices.bench-left` as a minus");
    assert_eq!(offered("devices[\"bench-left\"].session.history.und"), ["undo"], "what follows it is completed");
}

#[test]
fn the_functions_over_bytes_and_quantities_are_offered() {
    let names = |marked: &str, used_as: ScriptUse| -> Vec<String> {
        offered(marked, used_as).entries.into_iter().map(|entry| entry.name).collect()
    };
    for used_as in [ScriptUse::Program, ScriptUse::Analysis, ScriptUse::Decoder] {
        assert_eq!(names("let sum = crc16^", used_as), ["crc16_ccitt", "crc16_modbus"]);
        assert_eq!(names("bytes.u16^", used_as), ["u16_be", "u16_le"]);
        assert_eq!(names("level.val^", used_as), ["value"]);
        assert_eq!(names("level.numb^", used_as), ["number"]);
    }
    assert_eq!(names("chunk.sta^", ScriptUse::Decoder), ["start"]);
    assert_eq!(names("session.wait_e^", ScriptUse::Program), ["wait_error"]);
    assert_eq!(names("data.run_r^", ScriptUse::Program), ["run_recipe", "run_recipe_on_each"]);
    assert_eq!(names("data.run_r^", ScriptUse::Decoder), Vec::<String>::new(), "a decoder has no commands");
    assert_eq!(names("pw0.wait_e^", ScriptUse::Program), Vec::<String>::new(), "only the session has it");
}
