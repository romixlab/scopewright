//! The window of a file any reader may take in, over readers made up here (DATA-15).

use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers, Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, Values};
use eventfull_module_api::SettingsGroupOwned;
use eventfull_module_trial_api::{Ending, SETTINGS_MODEL, TrialSettingsOwned};
use eventfull_reader_api::{
    AxisOwned, AxisPlacesOwned, Extent, FoundOwned, LeftOutOwned, PartOwned, PartShapeOwned, QuantityOwned, ReaderInfoOwned, Sure,
};
use eventfull_table_api::{
    ColumnAt, ColumnOwned, ConditionOwned, ConditionValueOwned, KindOwned, NoteLevel, NoteOwned, Place, Role as ColumnRole, Stored,
};
use shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
use sw_data::import::{FileBytes, FileVersion, Importer, Looked, Offered, ReadAs, ReaderId, ReaderOffer};
use sw_data_api::{ImportAsOwned, ImportFromOwned};
use sw_import_ui::{FileImportWindow, FileImportWish, FileTakeIn, ImportSource};
use sw_modules::{Kept, kept_as};
use sw_ui_testkit::writes_in;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Index, Ppm, Second};

/// The settings group of the reader the app has never seen.
pub(super) const GROUP: &str = "test.lines";

/// The window and what it wished for, the oldest first.
pub(super) struct State {
    window: FileImportWindow,
    wishes: Vec<FileImportWish>,
}

pub(super) type Open = Harness<'static, State>;

fn source(name: &str) -> ImportSource {
    ImportSource {
        from: ImportFromOwned::Text(MaxLen::new("made up".to_owned()).expect("a short text")),
        name: name.to_owned(),
        size: Bytes::new(8 * 1024),
    }
}

/// A reader of the app without settings.
pub(super) fn reader(name: &str, sure: Sure) -> ReaderOffer {
    ReaderOffer {
        id: id(name),
        info: ReaderInfoOwned {
            id: name.to_owned(),
            label: format!("{name} files"),
            about: format!("Reads {name}."),
            extensions: Vec::new(),
            signatures: Vec::new(),
            settings: Vec::new(),
        },
        module_label: "Test readers".to_owned(),
        is_program: false,
        has_network: false,
        groups: Vec::new(),
        sure,
        reason: format!("The first bytes speak of {name}."),
    }
}

pub(super) fn id(name: &str) -> ReaderId {
    ReaderId { module: "test.readers".to_owned(), reader: name.to_owned() }
}

/// A program with a settings group the app has no type of.
pub(super) fn program(name: &str) -> ReaderOffer {
    let initial = TrialSettingsOwned {
        separator: ",".to_owned(),
        digits: None,
        header: true,
        ending: Ending::Lf,
        pause: Second::milli(5u8),
    };
    let mut offer = reader(name, Sure::Sure);
    offer.is_program = true;
    offer.module_label = "Lab tools".to_owned();
    offer.info.settings = vec![GROUP.to_owned()];
    offer.groups = vec![SettingsGroupOwned {
        id: GROUP.to_owned(),
        label: "Lines".to_owned(),
        model: SETTINGS_MODEL.to_vec(),
        initial: initial.to_ww_bytes_owned().expect("the settings encode"),
    }];
    offer
}

/// `readers`, the first the best.
pub(super) fn offered(readers: Vec<ReaderOffer>) -> Offered {
    Offered { readers, best: Some(Index::new(0)), kept: Kept::Unknown }
}

pub(super) fn column(name: &str, unit: &str, role: ColumnRole) -> ColumnOwned {
    ColumnOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        role,
        kind: KindOwned::Number { stored: Stored::F64 },
    }
}

fn condition(name: &str, value: ConditionValueOwned) -> ConditionOwned {
    ConditionOwned { name: name.to_owned(), value }
}

fn kelvin(value: f64) -> ConditionValueOwned {
    ConditionValueOwned::Number { value, unit: "K".to_owned() }
}

pub(super) fn table(name: &str) -> PartOwned {
    PartOwned {
        name: name.to_owned(),
        conditions: vec![
            condition("temperature", kelvin(4.2)),
            condition("board", ConditionValueOwned::Text("B3".to_owned())),
        ],
        shape: PartShapeOwned::Table {
            columns: vec![
                column("field", "T", ColumnRole::Independent),
                column("signal", "mV", ColumnRole::Measured),
            ],
            rows: Some(401),
        },
    }
}

/// The first rows of [table]; a value is missing in the second.
fn first() -> HeldTable {
    let columns = Columns::new(vec![Column::number("field", "T"), Column::number("signal", "mV")]).expect("two columns");
    let cells = vec![Values::Numbers(vec![0.5, 0.75]), Values::Numbers(vec![-12.25, f64::NAN])];
    HeldTable::new(columns, Conditions::default(), cells).expect("two lists as long")
}

fn grid(name: &str) -> PartOwned {
    let places = AxisPlacesOwned::Regular { first: 10.0, step: 0.5, count: 64 };
    PartOwned {
        name: name.to_owned(),
        conditions: Vec::new(),
        shape: PartShapeOwned::Grid {
            axes: vec![
                AxisOwned { name: "x".to_owned(), unit: "mm".to_owned(), places },
                AxisOwned {
                    name: "line".to_owned(),
                    unit: "nm".to_owned(),
                    places: AxisPlacesOwned::Listed(vec![488.0, 633.0]),
                },
            ],
            cells: QuantityOwned {
                name: "counts".to_owned(),
                unit: String::new(),
                stored: Stored::U16,
                complex: false,
            },
        },
    }
}

pub(super) fn looked(parts: Vec<PartOwned>) -> Looked {
    let first = parts.iter().map(|part| matches!(part.shape, PartShapeOwned::Table { .. }).then(first)).collect();
    Looked {
        found: FoundOwned { parts, ..FoundOwned::default() },
        first,
        version: version("first"),
    }
}

/// The version of the file that is known by `mark`.
fn version(mark: &str) -> FileVersion {
    FileVersion { size: Bytes::new(8 * 1024), mark: mark.to_owned() }
}

fn note(level: NoteLevel, place: Place, text: &str) -> NoteOwned {
    NoteOwned { level, place, text: text.to_owned() }
}

pub(super) fn open_named(name: &str, offered: Offered) -> Open {
    let state = State {
        window: FileImportWindow::new(source(name), offered),
        wishes: Vec::new(),
    };
    let builder = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(1000.0, 2200.0))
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

/// The window of `sweep.dat` after its first look found `found`.
fn open(offered: Offered, found: Looked) -> Open {
    let mut h = open_named("sweep.dat", offered);
    asked(&mut h);
    answer(&mut h, Ok(found));
    h
}

pub(super) fn answer(h: &mut Open, found: Result<Looked, &str>) {
    h.state_mut().window.looked(found.map_err(str::to_owned));
    h.run_steps(4);
}

/// Clicks the one control named `label`; the pointer goes then, so that no tooltip shows the name a second time.
pub(super) fn click(h: &mut Open, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(1);
    h.remove_cursor();
    h.run_steps(4);
}

/// Clicks the header that begins with `label`, and waits until it has opened.
fn unfold(h: &mut Open, label: &str) {
    h.get_by_role_and_label(Role::DisclosureTriangle, label).click();
    h.run_steps(1);
    h.remove_cursor();
    h.run_steps(30);
}

pub(super) fn type_in(h: &mut Open, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run_steps(2);
}

pub(super) fn is_off(h: &Open, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

pub(super) fn is_on(h: &Open, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

pub(super) fn value(h: &Open, label: &str) -> String {
    h.get_by_label(label).value().unwrap_or_default()
}

pub(super) fn says(h: &Open, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

fn wishes(h: &mut Open) -> Vec<FileImportWish> {
    core::mem::take(&mut h.state_mut().wishes)
}

/// The one wish since the last look.
pub(super) fn wish(h: &mut Open) -> FileImportWish {
    let mut wishes = wishes(h);
    assert_eq!(wishes.len(), 1, "one wish: {wishes:?}");
    wishes.remove(0)
}

/// The one look wished for since the last.
pub(super) fn asked(h: &mut Open) -> ReadAs {
    match wish(h) {
        FileImportWish::Look(read_as) => read_as,
        other => panic!("no look: {other:?}"),
    }
}

fn taken(h: &mut Open) -> FileTakeIn {
    match wish(h) {
        FileImportWish::TakeIn(taken) => *taken,
        other => panic!("nothing taken in: {other:?}"),
    }
}

/// The settings of [program] in `read_as`.
pub(super) fn settings(read_as: &ReadAs) -> TrialSettingsOwned {
    let [group] = read_as.settings.as_slice() else {
        panic!("one group: {read_as:?}");
    };
    assert_eq!(group.group, GROUP);
    TrialSettingsOwned::from_ww_bytes_owned(&group.value).expect("the settings read")
}

#[test]
fn the_best_reader_looks_at_once_and_enter_takes_its_table_in() {
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure)]));
    assert_eq!(asked(&mut h), ReadAs { reader: id("Magnet"), settings: Vec::new() }, "asked once, not each frame");
    assert!(is_on(&h, "Magnet files") && says(&h, "The first bytes speak of Magnet."));
    assert!(h.query_by_label("sure").is_some(), "how sure it is");
    assert!(is_off(&h, "Add the tables") && says(&h, "The file is being looked at"));
    answer(&mut h, Ok(looked(vec![table("run")])));
    h.key_press(Key::Enter);
    h.run_steps(3);
    let taken = taken(&mut h);
    assert_eq!(taken.seen.read_as.reader, id("Magnet"));
    let [part] = taken.parts.as_slice() else {
        panic!("one table: {taken:?}");
    };
    assert_eq!((part.part, part.path.0.as_str()), (Index::new(0), "data/sweep"));
    assert_eq!(part.conditions, table("run").conditions, "as the reader gives them");
    assert!(is_off(&h, "Add the table"), "it is not sent twice");
}

#[test]
fn where_none_is_the_best_the_person_is_asked() {
    let readers = vec![reader("Magnet", Sure::Perhaps), reader("Laser", Sure::Perhaps)];
    let mut h = open_named("sweep.dat", Offered { readers, best: None, kept: Kept::Unknown });
    assert!(wishes(&mut h).is_empty(), "nothing is chosen for the person");
    assert!(!is_on(&h, "Magnet files") && !is_on(&h, "Laser files"));
    assert!(says(&h, "2 readers may take this file, and none is sure to be the right one"));
    assert!(is_off(&h, "Add the tables") && says(&h, "No reader is chosen"));
    click(&mut h, "Laser files");
    assert_eq!(asked(&mut h).reader, id("Laser"));
    assert!(is_on(&h, "Laser files"));
}

#[test]
fn where_more_than_one_is_sure_the_text_does_not_say_that_none_is() {
    let readers = vec![reader("Magnet", Sure::Sure), reader("Laser", Sure::Sure)];
    let h = open_named("sweep.dat", Offered { readers, best: None, kept: Kept::Unknown });
    assert!(says(&h, "2 readers may take this file, and more than one fits it well. Choose one."));
    assert!(!says(&h, "none is sure"));
}

#[test]
fn another_reader_looks_anew_and_the_old_picture_goes() {
    let readers = vec![reader("Magnet", Sure::Sure), reader("Laser", Sure::Perhaps)];
    let mut h = open(offered(readers), looked(vec![table("run")]));
    assert!(h.query_by_label("Show table 1: run").is_some());
    click(&mut h, "Laser files");
    assert_eq!(asked(&mut h).reader, id("Laser"));
    assert!(h.query_by_label("Show table 1: run").is_none(), "what another reader found says nothing here");
    answer(&mut h, Ok(looked(vec![table("line")])));
    assert!(h.query_by_label("Show table 1: line").is_some());
}

#[test]
fn a_program_is_marked_as_from_outside() {
    let mut h = open_named("sweep.dat", offered(vec![program("Lines"), reader("Magnet", Sure::Perhaps)]));
    asked(&mut h);
    assert_eq!(h.query_all_by_label("from outside").count(), 1, "the one of the app is not");
    assert!(says(&h, "of the program Lab tools"));
}

#[test]
fn a_program_with_the_network_gets_the_file_only_once_it_is_chosen() {
    let mut away = program("Lines");
    away.has_network = true;
    // an offer that names it the best all the same
    let mut h = open_named("sweep.dat", offered(vec![away, reader("Magnet", Sure::Perhaps)]));
    assert!(wishes(&mut h).is_empty(), "no look by itself: that gives it the file");
    assert!(!is_on(&h, "Lines files") && is_off(&h, "Add the tables"));
    assert!(says(
        &h,
        "2 readers may take this file, and one with the network gets it only if you choose it. Choose one."
    ));
    let warned = "This program has the network. Once you choose it, it gets the file and can send it away.";
    assert_eq!(h.query_all_by_label(warned).count(), 1, "said before the choice, and of no other");
    click(&mut h, "Lines files");
    assert_eq!(asked(&mut h).reader, id("Lines"));
}

#[test]
fn a_program_with_the_network_is_not_chosen_where_it_is_the_only_one() {
    let mut away = program("Lines");
    away.has_network = true;
    let mut h = open_named("sweep.dat", offered(vec![away]));
    assert!(wishes(&mut h).is_empty() && !is_on(&h, "Lines files"));
    assert!(says(&h, "No reader is chosen. Choose one above"));
}

#[test]
fn readers_that_say_no_are_folded_with_their_reason() {
    let mut no = reader("Laser", Sure::No);
    no.reason = "It does not begin with LASER.".to_owned();
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure), no]));
    asked(&mut h);
    assert!(h.query_by_label("Laser files").is_none());
    unfold(&mut h, "1 reader for other files");
    assert!(is_off(&h, "Laser files"), "it can't be chosen");
    assert!(says(&h, "It does not begin with LASER."));
}

#[test]
fn many_readers_are_folded_and_none_is_lost() {
    let readers = (1..=8).map(|at| reader(&format!("Kind {at}"), Sure::Perhaps)).collect();
    let mut h = open_named("sweep.dat", Offered { readers, best: None, kept: Kept::Unknown });
    assert!(h.query_by_label("Kind 5 files").is_some() && h.query_by_label("Kind 6 files").is_none());
    unfold(&mut h, "3 readers that may take it too");
    click(&mut h, "Kind 8 files");
    assert_eq!(asked(&mut h).reader, id("Kind 8"));
}

#[test]
fn a_file_no_reader_takes_is_kept_as_it_is() {
    let mut h = open_named(
        "notes.bin",
        Offered {
            readers: vec![reader("Magnet", Sure::No)],
            best: None,
            kept: Kept::Unknown,
        },
    );
    assert!(wishes(&mut h).is_empty());
    assert!(says(&h, "No reader takes this file. It is kept as it is, and its bytes can be looked at."));
    assert!(h.query_by_label("As tables").is_none(), "with one way in there is nothing to choose");
    click(&mut h, "Add the file");
    let FileImportWish::KeepAsIs(new) = wish(&mut h) else {
        panic!("the file is kept");
    };
    assert_eq!((new.becomes, new.path.0.as_str()), (ImportAsOwned::File, "files/notes.bin"));
}

/// The window of the file `name` of `media_type`, which no reader takes.
fn only_kept(name: &str, media_type: &str) -> Open {
    let readers = vec![reader("Magnet", Sure::No)];
    open_named(name, Offered { readers, best: None, kept: kept_as(media_type) })
}

#[test]
fn a_picture_says_what_it_becomes_and_offers_no_choice() {
    let mut h = only_kept("setup.png", "image/png");
    assert!(says(&h, "A picture, 8") && says(&h, "The project keeps it as it is and shows it."));
    assert!(!says(&h, "No reader takes this file"), "it is no warning");
    for gone in ["As tables", "Keep as it is", "1 reader for other files"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    click(&mut h, "Add the file");
    let FileImportWish::KeepAsIs(new) = wish(&mut h) else {
        panic!("the picture is kept");
    };
    assert_eq!((new.becomes, new.path.0.as_str()), (ImportAsOwned::File, "files/setup.png"));
    assert!(says(&only_kept("notes.md", "text/markdown"), "A note, 8"));
}

#[test]
fn a_picture_nothing_draws_says_so() {
    let h = only_kept("setup.webp", "image/webp");
    assert!(says(&h, "A WebP picture, 8") && says(&h, "can't draw this format"));
    assert!(!says(&h, "No reader takes this file"));
}

#[test]
fn a_picture_that_a_reader_takes_too_has_the_choice() {
    let readers = vec![reader("Curves of pictures", Sure::Perhaps)];
    let h = open_named("plot.png", Offered { readers, best: Some(Index::new(0)), kept: kept_as("image/png") });
    assert!(!is_off(&h, "As tables") && !is_off(&h, "Keep as it is"));
}

#[test]
fn keep_as_it_is_stays_where_a_reader_takes_the_file() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    click(&mut h, "Keep as it is");
    click(&mut h, "Add the file");
    assert!(matches!(wish(&mut h), FileImportWish::KeepAsIs(_)));
}

#[test]
fn a_failed_look_says_why_and_can_be_repeated_or_kept() {
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure)]));
    asked(&mut h);
    answer(&mut h, Err("The file ends in the middle of a row."));
    assert!(says(
        &h,
        "The file can't be read: The file ends in the middle of a row. \"Keep as it is\" takes it in as a file."
    ));
    assert!(is_off(&h, "Add the tables"));
    click(&mut h, "Look again");
    assert_eq!(asked(&mut h).reader, id("Magnet"));
    answer(&mut h, Err("The file ends in the middle of a row."));
    click(&mut h, "Keep as it is");
    click(&mut h, "Add the file");
    assert!(matches!(wish(&mut h), FileImportWish::KeepAsIs(_)));
}

#[test]
fn settings_of_an_unknown_reader_are_a_form_and_a_change_looks_again() {
    let mut h = open_named("sweep.dat", offered(vec![program("Lines")]));
    assert!(settings(&asked(&mut h)).header, "the reader's own value");
    answer(&mut h, Ok(looked(vec![table("run")])));
    for name in ["Separator", "Digits", "Header", "Ending", "Pause"] {
        assert!(h.query_all_by_label(name).next().is_some(), "no row {name}");
    }
    h.get_by_role_and_label(Role::CheckBox, "Header").click();
    h.run_steps(4);
    h.remove_cursor();
    h.run_steps(2);
    assert!(!settings(&asked(&mut h)).header);
    assert!(h.query_by_label("Show table 1: run").is_some(), "the last picture stays");
    assert!(says(&h, "What is shown is from before") && is_off(&h, "Add the table"));
    answer(&mut h, Ok(looked(vec![table("run")])));
    click(&mut h, "Add the table");
    assert!(!settings(&taken(&mut h).seen.read_as).header, "it is taken in as it was looked at");
}

#[test]
fn the_newest_look_wins() {
    let mut h = open(offered(vec![program("Lines")]), looked(vec![table("run")]));
    type_in(&mut h, "Separator", ";");
    assert_eq!(settings(&asked(&mut h)).separator, ";");
    type_in(&mut h, "Separator", "|");
    assert_eq!(wishes(&mut h), [FileImportWish::StopLook], "one look at a time, and the old one is stopped once");
    answer(&mut h, Ok(looked(vec![table("old")])));
    assert!(h.query_by_label("Show table 1: old").is_none(), "its answer is thrown away");
    assert_eq!(settings(&asked(&mut h)).separator, "|");
    answer(&mut h, Ok(looked(vec![table("new")])));
    assert!(h.query_by_label("Show table 1: new").is_some());
    assert!(wishes(&mut h).is_empty());
}

#[test]
fn a_refused_setting_says_so_at_its_row() {
    let mut h = open_named("sweep.dat", offered(vec![program("Lines")]));
    asked(&mut h);
    h.state_mut().window.refused(GROUP, "separator", "The separator is in the names\u{202e} too");
    h.run_steps(4);
    let why = h.get_by_label(r"The separator is in the names\u{202e} too").rect();
    let row = |h: &Open, name| h.get_by_role_and_label(Role::TextInput, name).rect();
    assert!(
        why.top() >= row(&h, "Separator").bottom() && why.bottom() <= row(&h, "Pause").top(),
        "it stands at its row"
    );
    assert!(is_off(&h, "Add the tables") && says(&h, "The reader refuses a setting"));
    type_in(&mut h, "Separator", ";");
    asked(&mut h);
    answer(&mut h, Ok(looked(vec![table("run")])));
    assert!(!says(&h, "The separator is in the names") && !is_off(&h, "Add the table"));
}

#[test]
fn a_refusal_of_a_setting_the_form_does_not_have_is_still_said() {
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure)]));
    asked(&mut h);
    h.state_mut().window.refused("test.gone", "page", "There is no such page.");
    h.run_steps(4);
    assert!(says(&h, "The reader refuses its setting \"page\": There is no such page."));
}

#[test]
fn a_look_shows_how_far_it_is_and_can_be_stopped() {
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure)]));
    asked(&mut h);
    h.state_mut().window.look_went_on(Some(Ppm::new(250_000)));
    h.run_steps(2);
    assert!(h.query_by_label("Progress of the look at the file: 25 %").is_some());
    click(&mut h, "Stop looking");
    assert_eq!(wish(&mut h), FileImportWish::StopLook);
    assert!(is_off(&h, "Stop looking"));
    answer(&mut h, Err("It was stopped."));
    assert!(says(&h, "The look at the file was stopped.") && wishes(&mut h).is_empty());
    assert!(!says(&h, "can't be read"), "nothing is wrong with the file");
    click(&mut h, "Look again");
    asked(&mut h);
}

#[test]
fn a_table_is_shown_with_its_columns_conditions_and_first_rows() {
    let h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    for text in [
        "2 columns, 401 rows",
        "field",
        "T",
        "Was set",
        "signal",
        "mV",
        "Measured",
        "temperature",
        "4.2 K",
        "board",
        "B3",
    ] {
        assert!(h.query_all_by_label(text).next().is_some(), "{text} is not shown");
    }
    assert!(says(&h, "number, 64-bit float"));
    for text in ["The first 2 rows", "field T", "signal mV", "0.75", "-12.25", "missing"] {
        assert!(h.query_all_by_label(text).next().is_some(), "{text} is not shown");
    }
}

#[test]
fn of_several_tables_the_person_takes_some_under_their_names() {
    let found = looked(vec![table("up"), table("down"), table("up")]);
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), found);
    assert!(h.query_by_label("Add 3 tables").is_some(), "all are taken at first");
    assert_eq!(value(&h, "Name of table 2 in the project"), "sweep/down");
    assert_eq!(value(&h, "Name of table 3 in the project"), "sweep/up 2", "no two have one name");
    click(&mut h, "Take none");
    assert!(is_off(&h, "Add the tables") && says(&h, "No table is taken. Take at least one"));
    assert!(is_off(&h, "Name of table 2 in the project"));
    click(&mut h, "Take all");
    click(&mut h, "Take table 1");
    type_in(&mut h, "Name of table 2 in the project", "field down");
    click(&mut h, "Add 2 tables");
    let taken = taken(&mut h);
    let names: Vec<_> = taken.parts.iter().map(|part| (part.part, part.path.0.as_str())).collect();
    assert_eq!(names, [(Index::new(1), "data/field down"), (Index::new(2), "data/sweep/up 2")]);
}

#[test]
fn two_tables_of_one_name_are_told_and_found() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("up"), table("down")]));
    type_in(&mut h, "Name of table 2 in the project", "sweep/up");
    assert!(says(&h, "Table 1: Another table gets this name") && is_off(&h, "Add 2 tables"));
    type_in(&mut h, "Name of table 2 in the project", "a:b");
    assert!(says(&h, "Table 2: \"a:b\" can't be a part of its name"));
    click(&mut h, "Go to table 2");
    assert!(says(&h, "In table 2, \"down\""));
    click(&mut h, "Take table 2");
    assert!(!is_off(&h, "Add the table"), "what is not taken needs no name");
}

#[test]
fn two_tables_of_one_long_name_are_both_offered_a_name_that_fits() {
    let long = "x".repeat(255);
    let h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table(&long), table(&long)]));
    assert_eq!(value(&h, "Name of table 1 in the project"), format!("sweep/{long}"));
    assert_eq!(value(&h, "Name of table 2 in the project"), "table 2", "no room for a number behind it");
    assert!(!is_off(&h, "Add 2 tables"));
}

#[test]
fn a_new_look_keeps_what_was_picked() {
    let found = || looked(vec![table("up"), table("down")]);
    let mut h = open(offered(vec![program("Lines")]), found());
    click(&mut h, "Take table 1");
    type_in(&mut h, "Name of table 2 in the project", "mine");
    type_in(&mut h, "Separator", ";");
    asked(&mut h);
    answer(&mut h, Ok(found()));
    assert!(!is_on(&h, "Take table 1"));
    assert_eq!(value(&h, "Name of table 2 in the project"), "mine");
    type_in(&mut h, "Separator", "|");
    asked(&mut h);
    answer(&mut h, Ok(looked(vec![table("other")])));
    assert!(is_on(&h, "Take table 1"), "other tables are picked anew");
}

#[test]
fn a_grid_is_shown_and_says_why_it_is_not_taken() {
    let mut h = open(offered(vec![reader("Laser", Sure::Sure)]), looked(vec![table("spots"), grid("map")]));
    assert!(is_off(&h, "Take grid 2") && !is_on(&h, "Take grid 2"));
    click(&mut h, "Show grid 2: map");
    assert!(says(&h, "A grid can't be taken in yet"));
    assert!(says(&h, "64 places from 10 mm in steps of 0.5 mm") && says(&h, "2 places from 488 nm to 633 nm"));
    assert!(says(&h, "Its cells: counts, 16 bits"));
    click(&mut h, "Add the table");
    assert_eq!(taken(&mut h).parts.len(), 1);
}

#[test]
fn a_file_of_grids_alone_has_nothing_to_take() {
    let h = open(offered(vec![reader("Laser", Sure::Sure)]), looked(vec![grid("map")]));
    assert!(is_off(&h, "Take all") && is_off(&h, "Add the tables"));
    assert!(says(&h, "The file holds no table that can be taken in"));
}

#[test]
fn notes_stand_at_their_place_with_their_level() {
    let mut found = looked(vec![table("up"), table("down")]);
    found.found.notes = vec![
        note(NoteLevel::Told, Place::All, "Written by an old version."),
        note(NoteLevel::Failed, Place::Table(1), "The last block is damaged."),
        note(NoteLevel::Doubtful, Place::Column(ColumnAt { table: 1, column: 1 }), "The unit is guessed."),
    ];
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), found);
    assert!(says(&h, "Note: Written by an old version."));
    assert!(!says(&h, "The last block is damaged."), "it is about another table");
    click(&mut h, "Show table 2: down");
    assert!(says(&h, "Note: Written by an old version."));
    assert!(says(&h, "Failed: The last block is damaged."));
    assert!(says(&h, "Doubtful: Column 2, \"signal\": The unit is guessed."));
    assert!(h.query_by_label("Doubtful").is_some(), "the column is marked in the list too");
}

#[test]
fn a_failure_in_a_table_that_is_not_shown_is_told() {
    let mut found = looked(vec![table("up"), table("down")]);
    found.found.notes = vec![note(NoteLevel::Failed, Place::Table(1), "The last block is damaged.")];
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), found);
    let told = "The reader failed at something in table 2.";
    assert!(says(&h, told));
    click(&mut h, "Show table 2: down");
    assert!(!says(&h, told) && says(&h, "Failed: The last block is damaged."), "the note itself is there");
    click(&mut h, "Show table 1: up");
    click(&mut h, "Take table 2");
    assert!(!says(&h, told), "it is not taken");
}

#[test]
fn what_is_left_out_is_told_with_its_place() {
    let mut found = looked(vec![table("run")]);
    let left = |at: u64| LeftOutOwned { text: format!("Picture {at}."), at: Some(Extent { at, len: 64 }) };
    found.found.left_out = (1..=7).map(left).collect();
    found.found.left_out[1].at = None;
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), found);
    assert!(says(&h, "Left out of the file: 7 things"));
    assert!(says(&h, "Picture 1: 64 bytes from byte 1."));
    assert!(says(&h, "Picture 2. The reader does not say where it is."));
    assert!(!says(&h, "Picture 7"));
    unfold(&mut h, "2 further things left out");
    assert!(says(&h, "Picture 7: 64 bytes from byte 7."));
}

#[test]
fn conditions_of_the_person_join_those_of_the_file() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    click(&mut h, "Add a condition");
    type_in(&mut h, "Name of condition 1", "temperature");
    type_in(&mut h, "Value of condition 1", "300");
    assert!(says(&h, "Table 1 has a condition \"temperature\" from the file already") && is_off(&h, "Add the table"));
    type_in(&mut h, "Name of condition 1", "gain");
    click(&mut h, "Replace");
    click(&mut h, "Add the table");
    let taken = taken(&mut h);
    let mut all = table("run").conditions;
    all.push(condition("gain", ConditionValueOwned::Number { value: 300.0, unit: String::new() }));
    assert_eq!(taken.parts[0].conditions, all);
    assert!(taken.is_replacing);
}

#[test]
fn a_table_keeps_no_more_conditions_than_it_has_room_for() {
    let mut many = table("run");
    many.conditions = (0..70).map(|at| condition(&format!("k{at}"), kelvin(4.2))).collect();
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![many.clone()]));
    assert!(says(&h, "A table keeps at most 64 conditions. Left out, the last of the file: 6 in table 1."));
    click(&mut h, "Add a condition");
    type_in(&mut h, "Name of condition 1", "k69");
    type_in(&mut h, "Value of condition 1", "300");
    assert!(says(&h, "Left out, the last of the file: 7 in table 1."));
    click(&mut h, "Add the table");
    let taken = taken(&mut h);
    let mut kept = many.conditions[..63].to_vec();
    kept.push(condition("k69", ConditionValueOwned::Number { value: 300.0, unit: String::new() }));
    assert_eq!(taken.parts[0].conditions, kept, "the person's own is always there");
}

#[test]
fn an_import_shows_how_far_it_is_and_can_be_stopped() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    type_in(&mut h, "Name of table 1 in the project", "mine");
    click(&mut h, "Add the table");
    taken(&mut h);
    h.state_mut().window.import_went_on(Some(Ppm::new(2_000_000)));
    h.run_steps(2);
    assert!(h.query_by_label("Progress of the import: 100 %").is_some(), "no more than all of it");
    click(&mut h, "Stop the import");
    assert_eq!(wish(&mut h), FileImportWish::StopImport);
    assert!(is_off(&h, "Stop the import"));
    h.state_mut().window.sent(Err("It was stopped.".to_owned()));
    h.run_steps(4);
    assert!(says(&h, "It was not taken in: It was stopped."));
    assert_eq!(value(&h, "Name of table 1 in the project"), "mine");
    click(&mut h, "Add the table");
    taken(&mut h);
    click(&mut h, "Close");
    assert_eq!(wish(&mut h), FileImportWish::Close);
}

#[test]
fn a_file_that_changed_is_looked_at_again_and_taken_in_as_seen_then() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    assert!(h.query_by_label("Look again").is_none());
    click(&mut h, "Add the table");
    let seen = taken(&mut h).seen;
    assert_eq!((seen.version, seen.parts), (version("first"), vec![table("run")]));
    h.state_mut().window.sent(Err("The file is not the one that was looked at.".to_owned()));
    h.run_steps(4);
    click(&mut h, "Look again");
    asked(&mut h);
    let mut found = looked(vec![table("longer")]);
    found.version = version("second");
    answer(&mut h, Ok(found));
    assert!(!says(&h, "It was not taken in"), "that was about the older look");
    click(&mut h, "Add the table");
    let seen = taken(&mut h).seen;
    assert_eq!((seen.version, seen.parts), (version("second"), vec![table("longer")]));
}

#[test]
fn a_look_stopped_for_an_import_takes_its_refusal_not_away() {
    let mut h = open_named("sweep.dat", offered(vec![reader("Magnet", Sure::Sure)]));
    asked(&mut h);
    click(&mut h, "Keep as it is");
    click(&mut h, "Add the file");
    assert!(matches!(wishes(&mut h).as_slice(), [FileImportWish::KeepAsIs(_), FileImportWish::StopLook]));
    h.state_mut().window.sent(Err("The name is in use.".to_owned()));
    answer(&mut h, Ok(looked(vec![table("run")])));
    assert!(says(&h, "It was not taken in: The name is in use."));
}

#[test]
fn the_first_escape_ends_the_typing_and_the_second_closes() {
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table("run")]));
    type_in(&mut h, "Name of table 1 in the project", "mine");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(wishes(&mut h).is_empty());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(wishes(&mut h).first(), Some(&FileImportWish::Close));
}

#[test]
fn hostile_names_are_written_out_and_never_offered() {
    let hostile = "run\u{202e}\n\u{7}";
    let mut offer = program("Lines");
    offer.info.label = hostile.to_owned();
    offer.module_label = hostile.to_owned();
    offer.groups[0].label = hostile.to_owned();
    offer.reason = hostile.to_owned();
    let mut part = table(hostile);
    part.conditions = vec![condition(hostile, ConditionValueOwned::Text(hostile.to_owned()))];
    part.shape = PartShapeOwned::Table {
        columns: vec![column(hostile, hostile, ColumnRole::Measured)],
        rows: None,
    };
    let mut found = looked(vec![part, table("down")]);
    found.found.notes = vec![note(NoteLevel::Failed, Place::All, hostile)];
    found.found.left_out = vec![LeftOutOwned { text: hostile.to_owned(), at: None }];
    let mut h = open_named(hostile, offered(vec![offer]));
    asked(&mut h);
    answer(&mut h, Ok(found));
    assert!(says(&h, r"Import run\u{202e}"));
    assert!(says(&h, r"Failed: run\u{202e}"));
    for hidden in ['\u{202e}', '\u{7}'] {
        assert!(!says(&h, &hidden.to_string()), "{hidden:?} is shown as it is");
    }
    assert_eq!(value(&h, "Name of table 1 in the project"), "table 1");
    assert_eq!(value(&h, "Name of table 2 in the project"), "down");
}

/// A file held as its bytes, with its name.
pub(super) struct Held(pub(super) &'static str, pub(super) Vec<u8>);

impl FileBytes for Held {
    fn name(&self) -> &'static str {
        self.0
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(u64::try_from(self.1.len()).expect("a short file"))
    }

    fn mark(&self) -> String {
        "held".to_owned()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> std::io::Result<Vec<u8>> {
        let from = usize::try_from(at.get()).expect("within the file");
        Ok(self.1[from..from + len.get() as usize].to_vec())
    }

    fn unchanged(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What the app's reader finds in a WAV file of one second.
fn recorded() -> Looked {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("take.wav");
    let samples: Vec<i64> = (0..96_000).map(|k| k % 1_000).collect();
    let clip = sw_sound_testkit::Clip { rate: 48_000, bytes: 2 };
    clip.wav_channels(&file, 2, &samples).expect("written");
    let read_as = ReadAs {
        reader: ReaderId {
            module: sw_readers::MODULE.to_owned(),
            reader: sw_readers::SOUND.to_owned(),
        },
        settings: Vec::new(),
    };
    let mut held = Held("take.wav", std::fs::read(&file).expect("read"));
    Importer::in_place().look(&sw_modules::InUse::own().readers, &mut held, &read_as).expect("a sound")
}

#[test]
fn a_file_of_a_recording_is_offered_as_a_sound() {
    let found = recorded();
    let mut h = open(offered(vec![reader("Wave", Sure::Sure)]), found.clone());
    assert!(says(&h, "The file is a sound") && says(&h, "1 s, 48000 Hz, 2 channels, 16-bit"));
    assert!(h.query_by_label("As a sound").is_some() && h.query_by_label("As tables").is_none());
    click(&mut h, "Add the sound");
    let FileImportWish::TakeSound(taken) = wish(&mut h) else {
        panic!("the sound is not taken in")
    };
    assert_eq!((taken.read_as.reader, taken.looked.found), (id("Wave"), found.found));
}

#[test]
fn a_program_takes_no_sound_in_and_the_window_says_so() {
    let h = open(offered(vec![program("Wave")]), recorded());
    assert!(is_off(&h, "Add the sound"));
    assert!(says(&h, "A sound is taken in by a reader of the app alone"));
}

#[test]
fn very_long_texts_and_lists_are_bounded() {
    let long = "x".repeat(100_000);
    let mut offer = reader("Magnet", Sure::Sure);
    offer.info.label.clone_from(&long);
    offer.reason.clone_from(&long);
    let mut wide = table(&long);
    let columns = (0..4096).map(|at| column(&format!("c{at}"), "V", ColumnRole::Measured)).collect();
    wide.shape = PartShapeOwned::Table { columns, rows: Some(u64::MAX) };
    let text = |at| if at == 0 { long.clone() } else { "short".to_owned() };
    wide.conditions = (0..4096).map(|at| condition(&format!("k{at}"), ConditionValueOwned::Text(text(at)))).collect();
    let mut parts = vec![wide];
    parts.extend((1..256).map(|at| table(&format!("part {at}"))));
    let mut found = looked(parts);
    found.found.notes = (0..1024)
        .map(|at| note(NoteLevel::Told, Place::All, if at == 0 { &long } else { "short" }))
        .collect();
    let mut h = open(offered(vec![offer]), found);
    assert!(h.query_by_label("Add 256 tables").is_some());
    assert!(h.query_by_label("1019 further notes").is_some(), "the rest is folded, not dropped");
    assert_eq!(value(&h, "Name of table 1 in the project"), "sweep/table 1", "too long for a name");
    let all = h.query_all_by_label_contains("").count();
    assert!(all < 1000, "only what is in view is drawn: {all} nodes");
    assert!(!says(&h, &"x".repeat(1001)), "a text is cut");
    answer(&mut h, Err(&long));
    assert!(!says(&h, &"x".repeat(1001)), "a reason is cut");
}

#[test]
fn a_long_name_is_whole_in_its_tooltip() {
    let long = format!("{} end", "x".repeat(200));
    let mut h = open(offered(vec![reader("Magnet", Sure::Sure)]), looked(vec![table(&long)]));
    let ink = ve_theme::Tokens::of(&h.ctx, h.ctx.theme()).colors.text;
    assert!(!says(&h, &long) && !writes_in(&h, &long, ink), "the list has no room for it");
    h.get_by_role_and_label(Role::Button, &format!("Show table 1: {}", cut(&long))).hover();
    h.run_steps(6);
    assert!(writes_in(&h, &long, ink), "painted only, as the control has a name of its own");
}

/// `name` as a list shows it: its first 64 characters.
fn cut(name: &str) -> String {
    format!("{}…", name.chars().take(64).collect::<String>())
}

#[test]
fn a_text_for_the_reader_of_the_app_keeps_its_own_window() {
    let csv = id("csv");
    let is_for =
        |readers, best: Option<u32>| FileImportWindow::is_for(&Offered { readers, best: best.map(Index::new), kept: Kept::Unknown }, &csv);
    assert!(!is_for(vec![reader("csv", Sure::Sure)], Some(0)));
    assert!(is_for(vec![reader("Magnet", Sure::Sure), reader("csv", Sure::Perhaps)], Some(0)));
    assert!(is_for(vec![reader("csv", Sure::Perhaps)], None), "the person has to choose");
    let mut posing = reader("csv", Sure::Sure);
    posing.is_program = true;
    assert!(is_for(vec![posing], Some(0)), "a program is not the app");
}

#[test]
fn the_file_window_in_the_dark() {
    let mut found = looked(vec![table("up"), table("down"), grid("map")]);
    found.found.notes = vec![note(
        NoteLevel::Doubtful,
        Place::Column(ColumnAt { table: 0, column: 1 }),
        "The unit is guessed.",
    )];
    found.found.left_out = vec![LeftOutOwned {
        text: "A picture of the screen.".to_owned(),
        at: Some(Extent { at: 4096, len: 512 }),
    }];
    let mut h = open(offered(vec![program("Lines"), reader("Magnet", Sure::Perhaps)]), found);
    h.remove_cursor();
    h.run_steps(3);
    h.snapshot_options("file_import_window", &sw_ui_testkit::snapshot_options());
}
