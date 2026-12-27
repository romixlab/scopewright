//! What the table finds by a path, over the app's own commands.

use super::*;
use std::time::{Duration, Instant};
use ww_self::{Multiplicity, PropertyAccess};

/// The app's own table with the API once more as the device `pw0`.
fn with_device() -> Table {
    let mut table = crate::fake_table();
    let model = table.iter().next().expect("a command").model.clone();
    table.add("devices.pw0.", &[7, 0], &model);
    table
}

#[test]
fn a_path_gives_its_pattern_and_indices() {
    assert_eq!(pattern_of("a.b[3].c[*]"), Some(("a.b[*].c[*]".to_owned(), vec![Some(3), None])));
    assert_eq!(pattern_of("a.b"), Some(("a.b".to_owned(), vec![])));
    for wrong in ["a[", "a[x]", "a[-1]", "a[4294967296]"] {
        assert_eq!(pattern_of(wrong), None, "{wrong}");
    }
}

#[test]
fn the_api_gives_its_commands_with_their_effects() {
    let table = crate::fake_table();
    let undo = table.find("session.history.undo").expect("a command");
    assert_eq!(undo.command.kind, CommandKind::Method);
    assert!(!undo.command.effects.is_read(), "undo changes the project");
    assert!(table.is_area("session.history"), "an area is no command");
    assert!(table.command("session.history").is_none(), "an area is no command");
    assert!(table.starts("session.").count() > 10, "the area's commands");
    assert!(!table.is_cut(), "the API fits");
}
#[test]
fn a_table_is_made_well_within_a_frame() {
    let model = crate::fake_table().iter().next().expect("a command").model.clone();
    let from = Instant::now();
    let mut table = Table::default();
    table.add("", &[], &model);
    let took = from.elapsed();
    // expected: under 20 ms, a few in a release build; the limit is wide for a busy PC
    assert!(took < Duration::from_secs(1), "it took {took:?}");
    assert!(table.iter().count() > 100, "the whole API");
}

#[test]
fn a_device_is_an_area_with_its_commands() {
    let table = with_device();
    let undo = table.find("devices.pw0.session.history.undo").expect("a command of the device");
    assert!(undo.command.is_of_device, "it came with the device");
    assert_eq!(undo.ids[..2], [7, 0], "the ids lead through the device");
    assert!(!table.command("session.history.undo").expect("a command").is_of_device, "the app's own");
    assert!(table.roles().iter().any(|role| role.name == "pw0"), "it has a role");
    assert!(table.is_area("devices"), "a script may write `devices.pw0` too");
    assert_eq!(table.rooted("devices.pw0.session"), "devices.pw0.session");
    assert!(!crate::fake_table().is_area("devices"), "without a device there is none");
}

#[test]
fn a_role_alone_stands_for_its_device() {
    let table = with_device();
    assert_eq!(table.rooted("pw0.uart[i + 1].config"), "devices.pw0.uart[*].config");
    assert_eq!(table.rooted("session.new"), "session.new", "an area of the app comes first");
    assert_eq!(table.rooted("nothing.here"), "nothing.here", "it need not name anything");
}

#[test]
fn the_names_below_an_area_are_one_level_deep() {
    let table = crate::fake_table();
    let below = table.below("session");
    let history = below.iter().find(|below| below.name == "history").expect("an area");
    assert!(history.is_area && history.command.is_none(), "an area is no command");
    let new = below.iter().find(|below| below.name == "new").expect("a command");
    assert!(new.command.is_some() && !new.is_area, "a method has nothing below it");
    assert!(below.iter().all(|below| !below.name.contains(['.', '['])), "one level only");
    assert!(table.below("sess").is_empty(), "only a whole name is an area");
}

#[test]
fn a_name_that_nearly_fits_gives_the_nearest() {
    let table = with_device();
    for (path, meant) in [
        ("session.history.unod", "undo"),
        ("session.ihstory.undo", "history"),
        ("esssion.history.undo", "session"),
        ("pw0.session.history.und", "undo"),
        ("pw1.session.history.undo", "pw0"),
    ] {
        assert_eq!(table.nearest(path).as_deref(), Some(meant), "{path}");
    }
    for path in [
        "session.history.undo",
        "session.history",
        "session.qqqqqqqq",
        "",
        "session.",
        &"x".repeat(1000),
    ] {
        assert_eq!(table.nearest(path), None, "{path}");
    }
}

#[test]
fn wrong_letters_are_counted() {
    for (a, b, wrong) in [
        ("level", "leevl", 1),
        ("level", "level", 0),
        ("", "ab", 2),
        ("undo", "redo", 2),
        ("abc", "ac", 1),
    ] {
        let (letters_a, letters_b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        assert_eq!(wrong_letters(&letters_a, &letters_b), wrong, "{a} and {b}");
    }
}

#[test]
fn the_first_sentence_may_span_lines() {
    let docs = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
    assert_eq!(first_sentence(&docs(&[" Sets the", " level, e.g. 5 V. Then waits."])), "Sets the level, e.g. 5 V.");
    assert_eq!(first_sentence(&docs(&["One line", "", "More."])), "One line", "a paragraph ends it");
    assert_eq!(first_sentence(&[]), "", "no docs");
}

#[test]
fn a_level_reached_by_many_paths_is_held_once() {
    let mut model = (*crate::fake_table().iter().next().expect("a command").model).clone();
    let session = model.root.items.iter().find(|item| item.ident == "session").expect("an area").clone();
    let again = (0..8).map(|number| {
        let mut again = session.clone();
        again.ident = format!("again{number}");
        again
    });
    model.root.items.extend(again);
    let mut table = Table::default();
    table.add("", &[], &Arc::new(model));
    let item = |path: &str| table.command(path).expect(path).item.clone();
    assert!(
        Arc::ptr_eq(&item("again0.history.undo"), &item("again7.history.undo")),
        "one item, not a copy for each path"
    );
}

#[test]
fn a_long_first_sentence_is_cut() {
    let docs = vec!["\u{e4}".repeat(ABOUT_MAX); 1000];
    assert!(first_sentence(&docs).len() <= ABOUT_MAX, "a device may send megabytes");
}

#[test]
fn a_device_with_too_many_commands_takes_no_room_from_the_next() {
    let small = crate::fake_table().iter().next().expect("a command").model.clone();
    let mut large = (*small).clone();
    let area = large.root.items.iter().find(|item| item.ident == "session").expect("an area").clone();
    large.root.items = (0..COMMANDS_MAX)
        .map(|number| {
            let mut again = area.clone();
            again.ident = format!("again{number}");
            again
        })
        .collect();
    let mut table = crate::fake_table();
    table.add("devices.pw0.", &[], &Arc::new(large));
    table.add("devices.pw1.", &[], &small);
    assert!(table.command("devices.pw1.session.history.undo").is_some(), "`pw1` has its commands");
    assert!(table.is_cut_at("pw0.again9.nothing"), "`pw0` has more than the table");
    assert!(
        !table.is_cut_at("pw1.session.nothing") && !table.is_cut_at("session.nothing"),
        "the others are whole"
    );
}

#[test]
fn a_name_that_would_be_code_is_left_out() {
    let mut model = (*crate::fake_table().iter().next().expect("a command").model).clone();
    let area = model.root.items.iter_mut().find(|item| item.ident == "session").expect("an area");
    area.ident = "x(); session.close".to_owned();
    let mut table = Table::default();
    table.add("devices.pw0.", &[], &Arc::new(model));
    assert!(
        table.iter().all(|command| !command.path.contains("x()")),
        "a completion would write it into the text"
    );
    assert!(table.is_cut_at("pw0"), "and it is said that something is missing");
}

/// The app's own table with the device `pw0`, which has arrays of a property, a stream, a sink and a method.
fn with_arrays() -> Table {
    let mut table = crate::fake_table();
    let list = table.command("session.list").expect("a method");
    let array = |id: u32, name: &str, kind: ApiItemKindOwned| {
        let mut item = (*list.item).clone();
        item.id.0 = id;
        item.ident = name.to_owned();
        item.multiplicity = Multiplicity::Array { index_type_idx: None };
        item.kind = kind;
        item
    };
    let property = ApiItemKindOwned::Property {
        ty: TypeOwned::Bool,
        access: PropertyAccess::ReadWrite { observe: false },
        write_err_ty: None,
        errors: None,
        batched: None,
    };
    let mut model = (*list.model).clone();
    model.root.items = vec![
        array(3, "leds", property),
        array(4, "adcs", ApiItemKindOwned::Stream { ty: TypeOwned::Bool, is_up: true }),
        array(5, "lanes", ApiItemKindOwned::Stream { ty: TypeOwned::Bool, is_up: false }),
        array(6, "steps", list.item.kind.clone()),
    ];
    table.add("devices.pw0.", &[7], &Arc::new(model));
    table
}

#[test]
fn an_array_of_values_is_reached_by_its_index() {
    let table = with_arrays();
    for (path, kind) in [
        ("leds", CommandKind::Array),
        ("leds[2]", CommandKind::Property),
        ("adcs[2]", CommandKind::Stream),
        ("lanes[2]", CommandKind::Sink),
    ] {
        let found = table.command(&format!("devices.pw0.{path}"));
        assert_eq!(found.map(|command| command.kind), Some(kind), "{path}");
    }
    let led = table.find("devices.pw0.leds[2]").expect("a property");
    assert_eq!(led.ids, [7, 3, 2], "a request has the index too");
    assert!(!table.is_area("devices.pw0.leds[2]"), "a property is no area");
    assert!(table.command("devices.pw0.steps[2]").is_none(), "Rhai cannot call an element");
    let below = table.below("devices.pw0");
    let leds = below.iter().find(|below| below.name == "leds").expect("an array");
    assert!(!leds.is_area && leds.command.is_some_and(|command| command.kind == CommandKind::Array), "{leds:?}");
}

#[test]
fn an_element_of_an_array_is_helped_and_completed_as_a_value() {
    let table = with_arrays();
    let example = |path: &str| crate::help::help(path, &table).expect(path).example;
    assert_eq!(example("pw0.leds[*]"), "pw0.leds[0] = true;");
    assert_eq!(example("pw0.leds"), "pw0.leds;", "the array itself is not written");
    assert_eq!(example("pw0.adcs[1]"), "pw0.adcs[1].open();");
    let names = |text: &str| {
        let column = u32::try_from(text.len() + 1).expect("a short text");
        let at = sw_script_api::TextPlace { line: 1, column };
        let offered = crate::complete::complete(text, at, sw_script_api::ScriptUse::Program, &table);
        offered.entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>()
    };
    assert_eq!(names("pw0.lanes[1]."), ["send"]);
    assert!(names("pw0.leds[1] = ").contains(&"true".to_owned()), "a value of the element");
    assert!(!names("pw0.leds = ").contains(&"true".to_owned()), "the array takes none");
}

#[test]
fn a_role_that_is_no_word_is_named_in_brackets() {
    let mut table = with_device();
    let model = table.iter().next().expect("a command").model.clone();
    for role in ["bench-left", "2nd", "shared"] {
        table.add(&format!("devices.{role}."), &[8, 0], &model);
        let spelled = format!("devices[\"{role}\"].session.list");
        assert_eq!(table.spelled(&format!("devices.{role}.session.list")), spelled);
        assert_eq!(table.spelled(&format!("{role}.session.list")), spelled);
        assert_eq!(table.rooted(&spelled), format!("devices.{role}.session.list"), "and back");
        assert!(
            crate::help::help(&format!("{role}.session.list"), &table)
                .expect(role)
                .example
                .starts_with(&spelled)
        );
    }
    for path in ["pw0.session.list", "devices.pw0.session.list", "session.list", "default.x"] {
        assert_eq!(table.spelled(path), path);
    }
    assert_eq!(stars("a[f[\"x\"]].b[\"c.d\"]"), "a[*].b[*]", "only a name alone is one");
}

#[test]
fn a_function_of_the_language_is_near_too() {
    let table = with_device();
    assert_eq!(table.nearest("session.wait_errur").as_deref(), Some("wait_error"));
    assert_eq!(table.nearest("session.wait_error"), None, "nothing is wrong with it");
    assert_eq!(table.nearest("data.tables").as_deref(), Some("table"));
    assert_eq!(table.nearest("data.table"), None, "nothing is wrong with it");
}
