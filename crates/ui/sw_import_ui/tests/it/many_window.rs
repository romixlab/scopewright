//! The window of many files, over readers made up here (DATA-15).

use super::file_window::{GROUP, column, id, looked, offered, program, reader, settings, table};
use egui::accesskit::{Role, Toggled};
use egui::{Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_reader_api::{PartOwned, PartShapeOwned, Sure};
use eventfull_table_api::{NoteLevel, NoteOwned, Place, Role as ColumnRole};
use sw_data::import::{Looked, Offered, ReadAs};
use sw_import_ui::{FileTakeIn, ManyImportWindow, ManyImportWish, ManyLeftOut, ManySource};
use sw_module_form::{Groups, set};
use sw_modules::kept_as;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

struct State {
    window: ManyImportWindow,
    wishes: Vec<ManyImportWish>,
}

type Open = Harness<'static, State>;
type At = Index<Item, u32>;

fn source(name: &str, offered: Offered) -> ManySource {
    ManySource {
        name: name.to_owned(),
        size: Bytes::new(8 * 1024),
        offered: Ok(offered),
    }
}

/// `names`, each for the reader Magnet.
fn sources(names: &[&str]) -> Vec<ManySource> {
    names.iter().map(|name| source(name, offered(vec![reader("Magnet", Sure::Sure)]))).collect()
}

fn open(files: Vec<ManySource>, left: ManyLeftOut) -> Open {
    open_window(ManyImportWindow::new(files, left))
}

fn open_window(window: ManyImportWindow) -> Open {
    let state = State { window, wishes: Vec::new() };
    let builder = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(1000.0, 2600.0))
        .with_theme(Theme::Dark)
        .wgpu();
    let mut h = builder.build_ui_state(
        |ui, state: &mut State| {
            let wish = state.window.ui(ui.ctx());
            state.wishes.extend(wish);
        },
        state,
    );
    h.run_steps(4);
    h
}

/// The window of `names` after a look that found one table in each.
fn open_looked(names: &[&str]) -> Open {
    let mut h = open(sources(names), ManyLeftOut::default());
    for (at, _) in asked(&mut h) {
        h.state_mut().window.looked(at, Ok(looked(vec![table("run")])));
    }
    end_look(&mut h);
    h
}

fn end_look(h: &mut Open) {
    h.state_mut().window.look_ended(Ok(()));
    h.run_steps(4);
}

fn found(h: &mut Open, at: u32, found: Result<Looked, &str>) {
    h.state_mut().window.looked(Index::new(at), found.map_err(str::to_owned));
}

fn click(h: &mut Open, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(1);
    h.remove_cursor();
    h.run_steps(4);
}

/// Clicks the setting `Header` of the reader [program].
fn turn_header(h: &mut Open) {
    h.get_by_role_and_label(Role::CheckBox, "Header").click();
    h.run_steps(4);
    h.remove_cursor();
    h.run_steps(2);
}

fn is_off(h: &Open, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn is_ticked(h: &Open, file: &str) -> bool {
    h.get_by_label(&format!("Take the file {file}")).accesskit_node().toggled() == Some(Toggled::True)
}

fn says(h: &Open, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

/// The one wish since the last look.
fn wish(h: &mut Open) -> ManyImportWish {
    let mut wishes = core::mem::take(&mut h.state_mut().wishes);
    assert_eq!(wishes.len(), 1, "one wish: {wishes:?}");
    wishes.remove(0)
}

fn asked(h: &mut Open) -> Vec<(At, ReadAs)> {
    match wish(h) {
        ManyImportWish::Look(files) => files,
        other => panic!("no look: {other:?}"),
    }
}

fn taken(h: &mut Open) -> Vec<(At, FileTakeIn)> {
    match wish(h) {
        ManyImportWish::TakeIn(files) => files,
        other => panic!("nothing taken in: {other:?}"),
    }
}

fn places<T>(files: &[(At, T)]) -> Vec<u32> {
    files.iter().map(|(at, _)| at.get()).collect()
}

/// The names of the tables of `files`.
fn names(files: &[(At, FileTakeIn)]) -> Vec<&str> {
    files.iter().flat_map(|(_, file)| &file.parts).map(|part| part.path.0.as_str()).collect()
}

/// A table with another second column than [table].
fn other_table() -> PartOwned {
    let mut part = table("run");
    if let PartShapeOwned::Table { columns, .. } = &mut part.shape {
        columns[1] = column("phase", "deg", ColumnRole::Measured);
    }
    part
}

#[test]
fn all_files_are_looked_at_and_taken_in_with_one_click() {
    let mut h = open(sources(&["a.dat", "b.dat", "a.dat"]), ManyLeftOut::default());
    assert!(says(&h, "Import 3 files") && is_off(&h, "Add 0 of 3 files"));
    let looks = asked(&mut h);
    assert_eq!(places(&looks), [0, 1, 2], "all of them, once");
    assert!(looks.iter().all(|(_, read_as)| read_as.reader == id("Magnet")));
    for (at, _) in looks {
        h.state_mut().window.looked(at, Ok(looked(vec![table("run")])));
    }
    end_look(&mut h);
    click(&mut h, "Add 3 files");
    let files = taken(&mut h);
    assert_eq!(names(&files), ["data/a", "data/b", "data/a 2"], "as a single import names them, each once");
    for at in 0..3 {
        h.state_mut().window.taken(Index::new(at), Ok(()));
    }
    assert!(!h.state().window.is_done(), "not before the end is told");
    h.state_mut().window.sent(Ok(()));
    assert!(h.state().window.is_done());
}

#[test]
fn a_file_that_fails_and_one_that_differs_are_named_with_the_reason() {
    let mut h = open(sources(&["a.dat", "b.dat", "c.dat", "d.dat"]), ManyLeftOut::default());
    asked(&mut h);
    found(&mut h, 0, Ok(looked(vec![table("run")])));
    found(&mut h, 1, Err("The file ends in the middle of a row."));
    found(&mut h, 2, Ok(looked(vec![other_table()])));
    let mut doubtful = looked(vec![table("run")]);
    let text = "The clock was not set.".to_owned();
    doubtful.found.notes = vec![NoteOwned { level: NoteLevel::Doubtful, place: Place::All, text }];
    found(&mut h, 3, Ok(doubtful));
    end_look(&mut h);
    assert!(says(&h, "It can't be read: The file ends in the middle of a row.") && says(&h, "Left out"));
    assert!(says(&h, "Differs") && says(&h, "Column 2 of table 1 is \"phase\" in deg, numbers"));
    assert!(says(&h, "Doubtful") && says(&h, "The clock was not set."));
    click(&mut h, "Add 3 of 4 files");
    assert_eq!(places(&taken(&mut h)), [0, 2, 3], "the one that fails does not stop the others");
}

#[test]
fn a_click_shows_what_is_in_a_file_and_a_file_can_be_left_out() {
    let mut h = open(sources(&["a.dat", "b.dat"]), ManyLeftOut::default());
    asked(&mut h);
    found(&mut h, 0, Ok(looked(vec![table("first")])));
    found(&mut h, 1, Ok(looked(vec![table("second")])));
    end_look(&mut h);
    assert!(h.query_by_label("Show table 1: first").is_some());
    click(&mut h, "Show the file b.dat");
    assert!(h.query_by_label("Show table 1: second").is_some() && h.query_by_label("Show table 1: first").is_none());
    click(&mut h, "Take the file a.dat");
    assert!(!is_ticked(&h, "a.dat") && is_ticked(&h, "b.dat"));
    click(&mut h, "Add 1 of 2 files");
    assert_eq!(places(&taken(&mut h)), [1]);
}

#[test]
fn a_setting_holds_for_all_files_and_looks_again() {
    let files = ["a.dat", "b.dat"].map(|name| source(name, offered(vec![program("Lines")])));
    let mut h = open(files.into(), ManyLeftOut::default());
    assert!(asked(&mut h).iter().all(|(_, read_as)| settings(read_as).header), "the reader's own value");
    found(&mut h, 0, Ok(looked(vec![table("run")])));
    h.run_steps(2);
    turn_header(&mut h);
    assert_eq!(wish(&mut h), ManyImportWish::StopLook, "the look with the old setting is of no use");
    found(&mut h, 1, Ok(looked(vec![table("old")])));
    end_look(&mut h);
    let looks = asked(&mut h);
    assert_eq!(places(&looks), [0, 1], "also the one that was looked at");
    assert!(looks.iter().all(|(_, read_as)| !settings(read_as).header));
}

#[test]
fn files_of_another_reader_form_a_group_with_its_own_settings() {
    let mut files = sources(&["a.dat", "b.dat"]);
    files.push(source("c.txt", offered(vec![program("Lines")])));
    let mut h = open(files, ManyLeftOut::default());
    let readers: Vec<_> = asked(&mut h).into_iter().map(|(_, read_as)| read_as.reader).collect();
    assert_eq!(readers, [id("Magnet"), id("Magnet"), id("Lines")]);
    for at in 0..3 {
        found(&mut h, at, Ok(looked(vec![table("run")])));
    }
    end_look(&mut h);
    assert!(says(&h, "It has another reader than most files. Theirs: Magnet files"));
    assert!(h.query_by_label("Separator").is_none(), "the settings of the file shown only");
    click(&mut h, "Lines files: 1 file");
    assert!(h.query_all_by_label("Separator").next().is_some());
    turn_header(&mut h);
    assert_eq!(places(&asked(&mut h)), [2], "the others are as they were");
}

#[test]
fn a_stop_keeps_what_was_taken_in_and_says_which() {
    let mut h = open_looked(&["a.dat", "b.dat", "c.dat"]);
    click(&mut h, "Add 3 files");
    taken(&mut h);
    h.state_mut().window.import_went_on(Some(Index::new(1)), None);
    h.run_steps(2);
    assert!(says(&h, "Reading 3 files: b.dat"));
    click(&mut h, "Stop the import");
    assert_eq!(wish(&mut h), ManyImportWish::StopImport);
    h.state_mut().window.taken(Index::new(0), Ok(()));
    h.state_mut().window.sent(Ok(()));
    h.run_steps(4);
    assert!(!h.state().window.is_done(), "two are left");
    assert!(says(&h, "1 file taken into the project") && says(&h, "0 files failed, 2 not reached"));
    assert!(h.query_by_label("Taken in").is_some() && h.query_all_by_label("Not reached").count() == 2);
    assert!(is_off(&h, "Take the file a.dat"), "it is not taken in twice");
    click(&mut h, "Add 2 files");
    assert_eq!(places(&taken(&mut h)), [1, 2]);
}

#[test]
fn a_file_that_changed_since_is_refused_and_looked_at_again() {
    let mut h = open_looked(&["a.dat", "b.dat"]);
    click(&mut h, "Add 2 files");
    taken(&mut h);
    h.state_mut().window.taken(Index::new(0), Ok(()));
    let why = "The file is not the one that was looked at.";
    h.state_mut().window.taken(Index::new(1), Err(why.to_owned()));
    h.state_mut().window.sent(Ok(()));
    h.run_steps(4);
    assert!(says(&h, "Not taken in") && says(&h, why));
    assert_eq!(places(&asked(&mut h)), [1]);
}

#[test]
fn a_stopped_look_leaves_the_rest_until_it_is_asked_for() {
    let mut h = open(sources(&["a.dat", "b.dat"]), ManyLeftOut::default());
    asked(&mut h);
    found(&mut h, 0, Ok(looked(vec![table("run")])));
    click(&mut h, "Stop looking");
    assert_eq!(wish(&mut h), ManyImportWish::StopLook);
    end_look(&mut h);
    assert!(says(&h, "b.dat: It was not looked at with these settings, or leave the file out"));
    click(&mut h, "Look again");
    assert_eq!(places(&asked(&mut h)), [1]);
}

#[test]
fn what_was_left_out_is_said_with_its_names() {
    let left = ManyLeftOut {
        unknown: vec!["photo.xyz".to_owned(), "notes.xyz".to_owned()],
        others: vec!["older".to_owned()],
        ..ManyLeftOut::default()
    };
    let mut files = sources(&["a.dat"]);
    files.push(ManySource {
        name: "locked.dat".to_owned(),
        size: Bytes::new(0),
        offered: Err("The file can't be opened.".to_owned()),
    });
    let picture = Offered {
        readers: vec![reader("Magnet", Sure::No)],
        best: None,
        kept: kept_as("image/png"),
    };
    files.push(source("setup.png", picture));
    let mut h = open(files, left);
    assert_eq!(places(&asked(&mut h)), [0]);
    assert!(says(&h, "2 files of the folder left out: no reader knows them"));
    assert!(says(&h, "1 folder in the folder left out"));
    assert!(says(&h, "The file can't be opened.") && is_off(&h, "Take the file locked.dat"));
    assert!(says(&h, "It holds a picture, no tables. Import it on its own to keep it"));
    h.get_by_label_contains("no reader knows them").click();
    h.run_steps(1);
    h.remove_cursor();
    h.run_steps(30);
    assert!(says(&h, "photo.xyz") && says(&h, "notes.xyz"));
}

#[test]
fn a_reader_starts_with_what_was_set_before_and_tells_what_is_set() {
    let files = || ["a.dat", "b.dat"].map(|name| source(name, offered(vec![program("Lines")]))).into();
    let mut before = Groups::new();
    set(&mut before, (GROUP, &["header".to_owned()]), Some(false.into()));
    set(&mut before, ("test.other", &["header".to_owned()]), Some(true.into()));
    let mut h = open_window(ManyImportWindow::new(files(), ManyLeftOut::default()).with_settings(&before));
    assert!(asked(&mut h).iter().all(|(_, read_as)| !settings(read_as).header));
    before.remove("test.other");
    assert_eq!(h.state().window.settings(), [&before], "what is of no reader here is left out");

    let mut wrong = Groups::new();
    set(&mut wrong, (GROUP, &["header".to_owned()]), Some("of another version".into()));
    let mut h = open_window(ManyImportWindow::new(files(), ManyLeftOut::default()).with_settings(&wrong));
    assert!(asked(&mut h).iter().all(|(_, read_as)| settings(read_as).header), "the reader's own value");
}
