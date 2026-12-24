//! The table of the commands, their help and what is offered, over the real API and the dongle's.

use sw_mock_portwright::MockPortwright;
use sw_script::complete::{Offer, complete};
use sw_script::help::help;
use sw_script::help::shape::key;
use sw_script::{Command, Language, Table, check};
use sw_script_api::{ScriptUse, TextPlace};
use sw_script_rhai::Rhai;

/// The app's commands and those of a dongle at `pw0`.
fn table() -> Table {
    let mut table = Table::default();
    table.add("", &[], &sw_commands::api());
    let model = MockPortwright::start().api().api().expect("the mock tells its model");
    // which slot it is in does not matter: nothing is called
    table.add("devices.pw0.", &[0, 0], &model);
    table
}

/// The path of `command` as a script writes it, at the first of each array.
fn written(command: &Command) -> String {
    command.path.replace("[*]", "[0]")
}

#[test]
fn every_path_is_found() {
    let table = table();
    assert!(!table.is_cut(), "both fit");
    assert!(table.iter().any(|command| command.is_of_device), "the dongle has commands");
    for command in table.iter() {
        let path = written(command);
        let found = table.find(&path);
        assert_eq!(found.map(|found| found.command.path.as_str()), Some(command.path.as_str()), "{path}");
    }
}

#[test]
fn every_example_starts_with_its_path_and_passes_the_check() {
    let table = table();
    for command in table.iter() {
        let path = written(command);
        let help = help(&path, &table).expect(&path);
        assert!(help.example.starts_with(&path), "{path}: {}", help.example);
        let checked = Rhai.check(&help.example, ScriptUse::Program, &table);
        assert!(check::first_error(&checked).is_none(), "{}: {checked:?}", help.example);
    }
}

#[test]
fn any_word_is_a_key_of_a_map() {
    let table = table();
    for word in [
        "shared",
        "sync",
        "print",
        "call",
        "Fn",
        "type_of",
        "is_def_var",
        "nil",
        "_",
        "let",
        "exit",
        "global",
        "level",
    ] {
        let text = format!("let a = #{{ {}: 1 }};", key(word));
        let checked = Rhai.check(&text, ScriptUse::Program, &table);
        assert!(check::first_error(&checked).is_none(), "{text}: {checked:?}");
    }
}

#[test]
fn a_reserved_word_is_offered_in_quotes() {
    let text = "pw0.clock.steer(#{ sha";
    let column = u32::try_from(text.len() + 1).expect("a short text");
    let entries = complete(text, TextPlace { line: 1, column }, ScriptUse::Program, &table()).entries;
    assert!(entries.iter().any(|entry| entry.name == "\"shared\"" && entry.kind == Offer::Key), "{entries:?}");
}

#[test]
fn a_wrong_name_around_an_index_gives_the_nearest() {
    let table = table();
    for (path, meant) in [
        ("pw0.i2c[1].i2c_scna", "i2c_scan"),
        ("devices.pw0.i2c[*].i2c_scna", "i2c_scan"),
        ("pw0.i2c[ports.first + 1].i2c_scna", "i2c_scan"),
        ("pw0.gpoi[1].name", "gpio"),
    ] {
        assert_eq!(table.nearest(path).as_deref(), Some(meant), "{path}");
    }
    assert_eq!(table.nearest("pw0.i2c[1].i2c_scan"), None, "every part is right");
}

#[test]
fn a_property_of_a_dongle_is_completed_to_its_value() {
    let table = table();
    let offered = |text: &str| {
        let column = u32::try_from(text.chars().count() + 1).expect("a short text");
        complete(text, TextPlace { line: 1, column }, ScriptUse::Program, &table).entries
    };
    let has = |text: &str, name: &str, kind: Offer| {
        let entries = offered(text);
        assert!(
            entries.iter().any(|entry| entry.name == name && entry.kind == kind),
            "`{name}` at {text}: {entries:?}"
        );
    };
    has("pw", "pw0", Offer::Area);
    has("pw0.pl", "plug", Offer::Area);
    has("pw0.plug.vbus_mode = ", "\"ForceOff\"", Offer::Value);
    has("pw0.plug.vbus_mode = #{ ", "ForceOn", Offer::Key);
    has("pw0.plug.vbus_mode = #{ ForceOn: #{ ", "max_voltage", Offer::Key);
    let volts = offered("pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: ");
    let is_volts = |name: &str| name.starts_with("q(\"") && name.ends_with("V\")");
    assert!(volts.iter().any(|entry| entry.kind == Offer::Value && is_volts(&entry.name)), "{volts:?}");
}
