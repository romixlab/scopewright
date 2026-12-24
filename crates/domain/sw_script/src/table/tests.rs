//! What the table finds by a path, over the app's own commands.

use super::*;
use std::time::{Duration, Instant};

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
        ("session.history.udno", "undo"),
        ("session.histroy.undo", "history"),
        ("sesion.history.undo", "session"),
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
        ("level", "levle", 1),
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
    assert!(Arc::ptr_eq(&item("again0.history.undo"), &item("again7.history.undo")), "one item, not a copy for each path");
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
    large.root.items = (0..COMMANDS_MAX).map(|number| {
        let mut again = area.clone();
        again.ident = format!("again{number}");
        again
    }).collect();
    let mut table = crate::fake_table();
    table.add("devices.pw0.", &[], &Arc::new(large));
    table.add("devices.pw1.", &[], &small);
    assert!(table.command("devices.pw1.session.history.undo").is_some(), "`pw1` has its commands");
    assert!(table.is_cut_at("pw0.again9.nothing"), "`pw0` has more than the table");
    assert!(!table.is_cut_at("pw1.session.nothing") && !table.is_cut_at("session.nothing"), "the others are whole");
}

#[test]
fn a_name_that_would_be_code_is_left_out() {
    let mut model = (*crate::fake_table().iter().next().expect("a command").model).clone();
    let area = model.root.items.iter_mut().find(|item| item.ident == "session").expect("an area");
    area.ident = "x(); session.close".to_owned();
    let mut table = Table::default();
    table.add("devices.pw0.", &[], &Arc::new(model));
    assert!(table.iter().all(|command| !command.path.contains("x()")), "a completion would write it into the text");
    assert!(table.is_cut_at("pw0"), "and it is said that something is missing");
}
