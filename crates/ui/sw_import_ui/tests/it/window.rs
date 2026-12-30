//! The window over previews made up here.

use egui::accesskit::Toggled;
use egui::{Key, Modifiers, Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api_types::DataPathOwned;
use sw_data_api::{
    ColumnNameOwned, ColumnRoleOwned, ConditionSaysOwned, CsvChoicesOwned, CsvColumnOwned, CsvDecimal, CsvEncoding, CsvKind, CsvQuote,
    CsvSeparator, GuessOf, GuessSure, GuessWhyOwned, ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned,
    PREVIEW_COLUMNS_MAX, PreviewCellOwned, PreviewRowOwned, TimesColumnOwned,
};
use sw_import_ui::{ImportSource, ImportWindow, ImportWish};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index, Minutes};

/// The window and what it wished for, the oldest first.
struct State {
    window: ImportWindow,
    wishes: Vec<ImportWish>,
}

type Open = Harness<'static, State>;

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

fn source(name: &str) -> ImportSource {
    ImportSource {
        from: ImportFromOwned::Text(text("a,b\n1,2\n")),
        name: name.to_owned(),
        size: Bytes::new(8 * 1024),
    }
}

fn column(name: &str, role: ColumnRoleOwned) -> CsvColumnOwned {
    CsvColumnOwned {
        name: text(name),
        unit: text("V"),
        kind: CsvKind::Number,
        role,
        is_kept: true,
    }
}

/// The preview of `columns` with two rows below a head: each cell is `1.5`, the first of the second row `n/a`.
fn preview(columns: Vec<CsvColumnOwned>) -> ImportPreviewOwned {
    let shown = columns.len().min(PREVIEW_COLUMNS_MAX);
    let row = |line: u64, first: &str| {
        let cell = |at| PreviewCellOwned {
            text: text(if at == 0 { first } else { "1.5" }),
            is_refused: at == 0 && first == "n/a",
        };
        PreviewRowOwned {
            line: Index::new(line),
            cells: MaxLen::new((0..shown).map(cell).collect()).expect("few cells"),
        }
    };
    let left_out = u32::try_from(columns.len() - shown).expect("few columns");
    ImportPreviewOwned {
        choices: CsvChoicesOwned {
            encoding: CsvEncoding::Utf8,
            separator: CsvSeparator::Semicolon,
            quote: CsvQuote::Double,
            decimal: CsvDecimal::Point,
            grouping: None,
            comment: None,
            head: Some(Index::new(3)),
            units: None,
            first: Index::new(4),
            columns: MaxLen::new(columns).expect("columns a table takes"),
            utc_offset: Minutes::new(0),
        },
        rows: MaxLen::new(vec![row(4, "0.5"), row(5, "n/a")]).expect("two rows"),
        left_out: Count::new(left_out),
        guesses: MaxLen::new(vec![
            guess(GuessOf::Encoding, "every byte fits UTF-8", GuessSure::Likely, None),
            guess(GuessOf::Decimal, "no other sign is there", GuessSure::Open, Some("\"1,234\" is 1234")),
        ])
        .expect("two reasons"),
        times: None,
    }
}

fn guess(of: GuessOf, why: &str, sure: GuessSure, other: Option<&str>) -> GuessWhyOwned {
    GuessWhyOwned { of, why: text(why), sure, other: other.map(text) }
}

/// A sweep: a current that was set, a voltage, and the error of the voltage.
fn sweep() -> ImportPreviewOwned {
    preview(vec![
        column("Iout", ColumnRoleOwned::Independent),
        column("Vout", ColumnRoleOwned::Measured),
        column("Vout_err", ColumnRoleOwned::ErrorOf(ColumnNameOwned(text("Vout")))),
    ])
}

fn open_in(theme: Theme, source: ImportSource) -> Open {
    let state = State { window: ImportWindow::new(source), wishes: Vec::new() };
    let builder = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(1000.0, 1700.0))
        .with_theme(theme)
        .wgpu();
    let mut h = builder.build_ui_state(
        |ui, state: &mut State| {
            let wish = state.window.show(ui.ctx());
            state.wishes.extend(wish);
        },
        state,
    );
    h.run_steps(4);
    h
}

/// The window over `preview`, its first wish answered.
fn open(name: &str, preview: ImportPreviewOwned) -> Open {
    let mut h = open_in(Theme::Dark, source(name));
    answer(&mut h, Ok(preview));
    h.state_mut().wishes.clear();
    h
}

fn answer(h: &mut Open, preview: Result<ImportPreviewOwned, String>) {
    h.state_mut().window.previewed(preview);
    h.run_steps(4);
}

/// Clicks the one control named `label`; the pointer goes then, so that no tooltip shows the name a second time.
fn click(h: &mut Open, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(1);
    h.remove_cursor();
    h.run_steps(4);
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Open, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

fn enter(h: &mut Open) {
    h.key_press(Key::Enter);
    h.run_steps(3);
}

/// Picks `option` in the menu named `menu`.
fn pick(h: &mut Open, menu: &str, option: &str) {
    click(h, menu);
    click(h, option);
}

fn value(h: &Open, label: &str) -> String {
    h.get_by_label(label).value().unwrap_or_default()
}

fn is_off(h: &Open, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn says(h: &Open, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

/// The one wish since the last look.
fn wish(h: &mut Open) -> ImportWish {
    let mut wishes = core::mem::take(&mut h.state_mut().wishes);
    assert_eq!(wishes.len(), 1, "one wish: {wishes:?}");
    wishes.remove(0)
}

/// The choices of the one preview wished for since the last look.
fn asked(h: &mut Open) -> CsvChoicesOwned {
    match wish(h) {
        ImportWish::Preview(Some(choices)) => *choices,
        other => panic!("no preview with choices: {other:?}"),
    }
}

fn taken(h: &mut Open) -> NewImportOwned {
    match wish(h) {
        ImportWish::TakeIn(new) => *new,
        other => panic!("nothing taken in: {other:?}"),
    }
}

fn table(new: &NewImportOwned) -> &CsvChoicesOwned {
    match &new.becomes {
        ImportAsOwned::Table(Some(choices)) => choices,
        other => panic!("no table: {other:?}"),
    }
}

fn path(path: &str) -> DataPathOwned {
    DataPathOwned(text(path))
}

#[test]
fn it_asks_for_a_guess_once_and_enter_takes_the_table_in() {
    let mut h = open_in(Theme::Dark, source("sweep.csv"));
    assert_eq!(wish(&mut h), ImportWish::Preview(None), "asked once, not each frame");
    assert!(is_off(&h, "Add the table") && says(&h, "The first rows are not read yet"));
    answer(&mut h, Ok(sweep()));
    enter(&mut h);
    let new = taken(&mut h);
    assert_eq!(new.path, path("data/sweep"));
    assert_eq!(table(&new), &sweep().choices);
    assert!(is_off(&h, "Add the table"), "it is not sent twice");
    assert!(h.query_by_label("Cancel").is_none(), "nothing is taken back any more");
    h.get_by_label("Close").hover();
    h.run_steps(6);
    assert!(says(&h, "The import goes on"));
    h.remove_cursor();
    enter(&mut h);
    assert!(h.state().wishes.is_empty());
}

#[test]
fn a_refused_import_says_why_and_keeps_what_was_typed() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name in the project", "sweeps/gain");
    click(&mut h, "Add the table");
    assert_eq!(taken(&mut h).path, path("data/sweeps/gain"));
    h.state_mut().window.sent(Err("The name is in use.".to_owned()));
    h.run_steps(2);
    assert!(says(&h, "It was not taken in: The name is in use."));
    assert_eq!(value(&h, "Name in the project"), "sweeps/gain");
    click(&mut h, "Replace");
    click(&mut h, "Add the table");
    assert!(taken(&mut h).replace);
}

#[test]
fn each_part_of_a_column_is_corrected() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name of column 1", "load current");
    type_in(&mut h, "Unit of column 1", "A");
    pick(&mut h, "Role of column 1", "Names the row");
    click(&mut h, "Keep column 3");
    assert!(h.state().wishes.is_empty(), "none of these changes what the rows show");
    click(&mut h, "Add the table");
    let new = taken(&mut h);
    let columns = &table(&new).columns;
    assert_eq!((columns[0].name.as_str(), columns[0].unit.as_str()), ("load current", "A"));
    assert_eq!(columns[0].role, ColumnRoleOwned::Label);
    assert!(columns[1].is_kept && !columns[2].is_kept);
}

#[test]
fn another_kind_reads_the_rows_again_and_has_no_unit() {
    let mut h = open("sweep.csv", sweep());
    pick(&mut h, "Kind of column 1", "Text");
    let choices = asked(&mut h);
    assert_eq!((choices.columns[0].kind, choices.columns[0].unit.as_str()), (CsvKind::Text, ""));
    assert!(is_off(&h, "Unit of column 1"));
    assert!(is_off(&h, "Add the table") && says(&h, "being read again"));
    let mut read = sweep();
    read.rows[1].cells[0].is_refused = false;
    answer(&mut h, Ok(read));
    assert!(!is_off(&h, "Add the table") && !says(&h, "does not fit"));
}

#[test]
fn an_error_follows_the_column_it_belongs_to() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name of column 2", "output");
    click(&mut h, "Add the table");
    let of = ColumnRoleOwned::ErrorOf(ColumnNameOwned(text("output")));
    assert_eq!(table(&taken(&mut h)).columns[2].role, of);
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "Keep column 2");
    assert!(is_off(&h, "Add the table") && says(&h, "Column 3: It is the error of a column that is not kept"));
    pick(&mut h, "Role of column 3", "Error of Iout");
    click(&mut h, "Add the table");
    let of = ColumnRoleOwned::ErrorOf(ColumnNameOwned(text("Iout")));
    assert_eq!(table(&taken(&mut h)).columns[2].role, of);
}

#[test]
fn an_error_of_a_column_that_is_not_there_is_said() {
    let nowhere = ColumnRoleOwned::ErrorOf(ColumnNameOwned(text("Vin")));
    let h = open("sweep.csv", preview(vec![column("Vout_err", nowhere)]));
    assert!(is_off(&h, "Add the table") && says(&h, "Column 1: It is the error of a column that is not there"));
}

#[test]
fn a_name_twice_or_empty_is_said_at_its_column() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name of column 1", "Vout");
    let twice = "Another column has this name. Change one of them.";
    assert_eq!(h.query_all_by_label(twice).count(), 2, "at both columns");
    assert!(is_off(&h, "Add the table") && says(&h, "Column 1: Another column has this name"));
    enter(&mut h);
    assert!(h.state().wishes.is_empty(), "Enter takes nothing in either");
    type_in(&mut h, "Name of column 1", " ");
    assert_eq!(h.query_all_by_label("It has no name. Type one.").count(), 1);
    // a column left out may be named as it likes
    click(&mut h, "Keep column 1");
    assert!(!is_off(&h, "Add the table"));
    click(&mut h, "Keep none");
    assert!(is_off(&h, "Add the table") && says(&h, "No column is kept"));
    assert!(is_off(&h, "Keep none"));
}

#[test]
fn of_4096_columns_only_those_in_view_are_drawn() {
    let mut columns: Vec<_> = (0..4096).map(|at| column(&format!("ch{at}"), ColumnRoleOwned::Measured)).collect();
    columns[4000].name = text("ch7");
    columns[7].is_kept = false;
    let mut h = open("wide.csv", preview(columns));
    let drawn = |h: &Open| h.query_all_by_label_contains("Name of column").count();
    assert!((1..20).contains(&drawn(&h)), "{} are drawn", drawn(&h));
    assert!(says(&h, "4032 are left out"));
    assert!(h.query_by_label("Go to column 8").is_none());
    click(&mut h, "Keep all");
    assert!(says(&h, "4096 of 4096 columns kept"));
    click(&mut h, "Go to column 8");
    type_in(&mut h, "Name of column 8", "spare");
    assert!((1..20).contains(&drawn(&h)));
    click(&mut h, "Role of column 8");
    assert!(h.query_all_by_label_contains("Error of ch").count() < 20, "the menu draws those in view too");
    h.key_press(Key::Escape);
    h.run_steps(3);
    click(&mut h, "Add the table");
    let new = taken(&mut h);
    assert_eq!(table(&new).columns.len(), 4096);
    assert_eq!(table(&new).columns[7].name.as_str(), "spare");
}

#[test]
fn a_corrected_separator_has_the_columns_guessed_again_and_corrections_stay() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name of column 1", "load");
    click(&mut h, "Tab");
    let choices = asked(&mut h);
    assert_eq!(choices.separator, CsvSeparator::Tab);
    assert!(choices.columns.is_empty(), "no column: they are guessed under the new separator");
    let mut again = sweep();
    again.choices.separator = CsvSeparator::Tab;
    answer(&mut h, Ok(again));
    assert_eq!(value(&h, "Name of column 1"), "load");
    click(&mut h, "UTF-16 LE");
    assert_eq!(asked(&mut h).encoding, CsvEncoding::Utf16Le);
    answer(&mut h, Ok(preview(vec![column("other", ColumnRoleOwned::Measured)])));
    assert_eq!(value(&h, "Name of column 1"), "other", "another number of columns: they are others");
}

#[test]
fn a_kind_corrected_before_a_guess_reads_the_rows_once_more() {
    let mut h = open("sweep.csv", sweep());
    pick(&mut h, "Kind of column 1", "Text");
    asked(&mut h);
    answer(&mut h, Ok(sweep()));
    click(&mut h, "Tab");
    asked(&mut h);
    answer(&mut h, Ok(sweep()));
    assert_eq!(asked(&mut h).columns[0].kind, CsvKind::Text, "the rows came with the guessed kind");
}

#[test]
fn what_a_later_version_sends_is_shown_as_unknown_and_never_sent_as_another() {
    let mut read = sweep();
    read.choices.separator = CsvSeparator::Unknown(9);
    read.choices.columns[0].kind = CsvKind::Unknown(9);
    read.choices.columns[1].role = ColumnRoleOwned::Unknown(9);
    read.guesses = MaxLen::new(vec![guess(GuessOf::Encoding, "it fits", GuessSure::Unknown(9), None)]).expect("one reason");
    let mut h = open("sweep.csv", read.clone());
    assert!(h.query_by_label("Unknown").is_some(), "the separator");
    assert!(is_off(&h, "Add the table") && says(&h, "This version does not know the separator"));
    assert!(says(&h, "This version does not know its kind. Pick one.") && says(&h, "This version does not know its role. Pick one."));
    assert!(says(&h, "Look at \"Encoding\""), "a guess of unknown sureness is looked at");
    assert!(h.state().wishes.is_empty());
    click(&mut h, "Tab");
    let choices = asked(&mut h);
    assert_eq!(choices.separator, CsvSeparator::Tab);
    read.choices.separator = CsvSeparator::Tab;
    answer(&mut h, Ok(read));
    pick(&mut h, "Kind of column 1", "Number");
    assert!(h.state().wishes.is_empty() && is_off(&h, "Add the table"), "the role is still unknown");
    pick(&mut h, "Role of column 2", "Measured");
    let columns = asked(&mut h).columns;
    assert_eq!((columns[0].kind, &columns[1].role), (CsvKind::Number, &ColumnRoleOwned::Measured));
}

#[test]
fn a_mistyped_head_gives_the_first_row_and_the_units_back() {
    let mut read = sweep();
    (read.choices.first, read.choices.units) = (Index::new(5), Some(Index::new(4)));
    let mut h = open("sweep.csv", read.clone());
    type_in(&mut h, "Head line", "40");
    enter(&mut h);
    let choices = asked(&mut h);
    assert_eq!((choices.first, choices.units), (Index::new(40), None));
    answer(&mut h, Ok(read));
    type_in(&mut h, "Head line", "4");
    enter(&mut h);
    let choices = asked(&mut h);
    assert_eq!((choices.first, choices.units), (Index::new(5), Some(Index::new(4))));
}

#[test]
fn a_text_that_can_not_be_guessed_is_read_as_the_person_says() {
    let mut h = open_in(Theme::Dark, source("sweep.csv"));
    h.state_mut().wishes.clear();
    answer(&mut h, Err("a quote is open".to_owned()));
    click(&mut h, "Read again");
    assert_eq!(wish(&mut h), ImportWish::Preview(None), "nothing was chosen: it is guessed again");
    answer(&mut h, Err("a quote is open".to_owned()));
    click(&mut h, "Quotes, comments, a line of units and the clock of dates");
    click(&mut h, "No quotes");
    let choices = asked(&mut h);
    assert!(choices.quote == CsvQuote::Off && choices.columns.is_empty());
    answer(&mut h, Ok(sweep()));
    assert_eq!(value(&h, "Name of column 1"), "Iout");
    click(&mut h, "Add the table");
    assert_eq!(table(&taken(&mut h)).quote, CsvQuote::Off);
}

#[test]
fn columns_that_a_failed_preview_was_to_bring_are_asked_for_again() {
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "Tab");
    asked(&mut h);
    answer(&mut h, Err("the reader ended".to_owned()));
    pick(&mut h, "Kind of column 1", "Text");
    let choices = asked(&mut h);
    assert!(
        choices.separator == CsvSeparator::Tab && choices.columns.is_empty(),
        "guessed for the new separator"
    );
}

#[test]
fn an_error_and_its_column_hold_numbers() {
    let mut h = open("sweep.csv", sweep());
    pick(&mut h, "Kind of column 2", "Text");
    assert!(is_off(&h, "Add the table") && says(&h, "Column 3: It is the error of a column that holds no numbers"));
    let mut h = open("sweep.csv", sweep());
    pick(&mut h, "Kind of column 3", "Text");
    assert!(is_off(&h, "Add the table") && says(&h, "Column 3: It is an error, so it has to hold numbers"));
}

#[test]
fn an_error_is_in_a_unit_that_goes_with_its_column() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Unit of column 3", "A");
    enter(&mut h);
    assert!(is_off(&h, "Add the table") && says(&h, "Column 3: Its unit does not go with that of the column"));
    assert!(h.state().wishes.is_empty(), "Enter takes nothing in while the button is off");
    type_in(&mut h, "Unit of column 3", "mV");
    assert_eq!(value(&h, "Unit of column 3"), "mV");
    assert!(!says(&h, "Its unit does not go with"), "mV goes with V");
    assert!(!is_off(&h, "Add the table"), "nothing else keeps the button off");
    // the field took each key already, so Enter answers the window
    enter(&mut h);
    assert_eq!(table(&taken(&mut h)).columns[2].unit.as_str(), "mV");
}

#[test]
fn one_preview_is_on_its_way_and_the_newest_choices_follow_it() {
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "Tab");
    assert_eq!(asked(&mut h).separator, CsvSeparator::Tab);
    click(&mut h, "Bar");
    click(&mut h, "Spaces");
    assert!(h.state().wishes.is_empty(), "a second wish waits");
    assert!(h.query_by_label("n/a").is_some(), "the older rows stay");
    answer(&mut h, Ok(sweep()));
    assert_eq!(asked(&mut h).separator, CsvSeparator::Spaces);
    answer(&mut h, Ok(sweep()));
    assert!(h.state().wishes.is_empty());
}

#[test]
fn a_comma_is_never_separator_and_decimal_sign() {
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "1,000");
    let choices = asked(&mut h);
    assert_eq!(choices.grouping.expect("digits are grouped").as_str(), ",");
    answer(&mut h, Ok(sweep()));
    click(&mut h, "1,5");
    let choices = asked(&mut h);
    assert_eq!(choices.decimal, CsvDecimal::Comma);
    assert_eq!(choices.grouping.expect("still grouped").as_str(), ".");
    assert!(is_off(&h, "Comma"));
}

#[test]
fn lines_are_shown_from_1_and_sent_from_0() {
    let mut h = open("sweep.csv", sweep());
    assert_eq!((value(&h, "Head line"), value(&h, "First row line")), ("4".to_owned(), "5".to_owned()));
    assert!(h.query_by_label("6").is_some(), "the second row begins at line 6");
    type_in(&mut h, "Head line", "7");
    enter(&mut h);
    let choices = asked(&mut h);
    assert_eq!(
        (choices.head, choices.first),
        (Some(Index::new(6)), Index::new(7)),
        "the rows begin below the names"
    );
    answer(&mut h, Ok(sweep()));
    type_in(&mut h, "Head line", "");
    h.key_press(Key::Backspace);
    h.run_steps(2);
    enter(&mut h);
    assert_eq!(asked(&mut h).head, None);
}

#[test]
fn the_first_row_and_what_few_texts_need_are_corrected() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "First row line", "9");
    enter(&mut h);
    assert_eq!(asked(&mut h).first, Index::new(8));
    answer(&mut h, Ok(sweep()));
    click(&mut h, "Quotes, comments, a line of units and the clock of dates");
    click(&mut h, "Single");
    assert_eq!(asked(&mut h).quote, CsvQuote::Single);
    answer(&mut h, Ok(sweep()));
    type_in(&mut h, "Comment sign", "#");
    enter(&mut h);
    assert_eq!(asked(&mut h).comment.expect("a comment sign").as_str(), "#");
    answer(&mut h, Ok(sweep()));
    type_in(&mut h, "Units line", "5");
    enter(&mut h);
    assert_eq!(asked(&mut h).units, Some(Index::new(4)));
    answer(&mut h, Ok(sweep()));
    type_in(&mut h, "Clock offset in minutes", "60");
    enter(&mut h);
    let choices = asked(&mut h);
    assert_eq!((choices.utc_offset, choices.columns.len()), (Minutes::new(60), 3), "the columns stay as they are");
}

#[test]
fn a_line_that_can_not_be_is_said_and_nothing_is_asked() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Head line", "x");
    enter(&mut h);
    assert!(h.state().wishes.is_empty(), "Enter ends the typing and takes nothing in");
    assert!(says(&h, "\"x\" was not taken. A line is a number from 1."));
    assert_eq!(value(&h, "Head line"), "4", "the field shows what is used");
    enter(&mut h);
    assert!(h.state().wishes.is_empty() && is_off(&h, "Add the table"), "nor does a second Enter");
    click(&mut h, "Leave it as it was");
    click(&mut h, "Add the table");
    assert_eq!(table(&taken(&mut h)).head, Some(Index::new(3)));
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "First row line", "2");
    enter(&mut h);
    assert!(says(&h, "The line with the names has to stand above the first row"));
    assert!(is_off(&h, "Add the table") && h.state().wishes.is_empty());
}

#[test]
fn each_guess_says_why_and_an_open_one_is_marked_until_a_person_chose() {
    let mut h = open("sweep.csv", sweep());
    h.get_by_label("Encoding").hover();
    h.run_steps(6);
    assert!(says(&h, "Guessed: every byte fits UTF-8. It is likely."));
    assert!(says(&h, "Look at \"Decimal sign\": no other sign is there. Or: \"1,234\" is 1234."));
    assert!(!says(&h, "Look at \"Encoding\""));
    click(&mut h, "\"Decimal sign\" is right");
    assert!(!says(&h, "Look at \"Decimal sign\""));
    assert!(h.state().wishes.is_empty(), "nothing changed");
}

#[test]
fn an_open_kind_is_marked_at_its_column() {
    let mut read = sweep();
    let open_kind = guess(GuessOf::Kind(Index::new(1)), "both orders fit", GuessSure::Open, Some("the month is first"));
    read.guesses = MaxLen::new(vec![open_kind]).expect("one reason");
    let mut h = open("sweep.csv", read);
    let marked = "Look at the kind: both orders fit. Or: the month is first.";
    assert!(h.query_by_label(marked).is_some());
    pick(&mut h, "Kind of column 2", "Number");
    assert!(h.query_by_label(marked).is_none(), "a person chose, if only the same");
}

#[test]
fn refused_cells_are_counted_for_the_columns_kept() {
    let mut h = open("sweep.csv", sweep());
    assert!(says(&h, "1 cell does not fit its column and would be missing"));
    click(&mut h, "Keep column 1");
    assert!(!says(&h, "does not fit its column"));
}

#[test]
fn a_text_that_is_no_table_is_kept_as_it_is() {
    let mut h = open_in(Theme::Dark, source("notes.bin"));
    h.state_mut().wishes.clear();
    answer(&mut h, Err("The file is no text.".to_owned()));
    assert!(says(&h, "The text can't be read as a table: The file is no text."));
    assert!(is_off(&h, "Add the table"));
    click(&mut h, "Keep as it is");
    assert!(says(&h, "It adds 8.0 KiB to the project."));
    click(&mut h, "Add the file");
    let new = taken(&mut h);
    assert_eq!((new.path, new.becomes), (path("files/notes.bin"), ImportAsOwned::File));
}

#[test]
fn a_file_of_the_project_is_not_kept_twice() {
    let kept = ImportSource {
        from: ImportFromOwned::Kept(path("files/sweep.csv")),
        ..source("sweep.csv")
    };
    let h = open_in(Theme::Dark, kept);
    assert!(is_off(&h, "Keep as it is"));
}

#[test]
fn a_pasted_text_is_asked_for_a_name() {
    let mut h = open("", sweep());
    assert!(says(&h, "Import the pasted text"));
    assert!(is_off(&h, "Add the table") && says(&h, "It has no name yet. Type one."));
    type_in(&mut h, "Name in the project", "pasted");
    click(&mut h, "Add the table");
    assert_eq!(taken(&mut h).path, path("data/pasted"));
}

#[test]
fn each_part_of_the_path_is_checked() {
    let mut h = open("sweep.csv", sweep());
    for (typed, why) in [
        ("sweeps/../gain", "\"..\" can't be a part of its name: the name is that of a folder"),
        ("sweeps//gain", "\"\" can't be a part of its name: the name is empty"),
        ("aux/gain", "\"aux\" can't be a part of its name: the name is that of a device on Windows"),
        ("sweeps/gain.", "the name ends in a dot or a space"),
    ] {
        type_in(&mut h, "Name in the project", typed);
        assert!(is_off(&h, "Add the table") && says(&h, why), "{typed}");
    }
}

#[test]
fn a_name_from_outside_that_hides_something_is_written_out_and_not_offered() {
    let h = open("gain\u{202e}vsc.exe", preview(vec![column("V\u{202e}out", ColumnRoleOwned::Measured)]));
    assert!(says(&h, r"Import gain\u{202e}vsc.exe"));
    assert_eq!(value(&h, "Name in the project"), "");
    assert!(is_off(&h, "Add the table") && says(&h, "Its own name can't be used: the name holds U+202E"));
    assert_eq!(value(&h, "Name of column 1"), r"V\u{202e}out");
}

#[test]
fn conditions_and_a_note_go_with_the_table() {
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "Add a condition");
    assert!(is_off(&h, "Add the table") && says(&h, "Condition 1 has no name"));
    type_in(&mut h, "Name of condition 1", "temperature");
    type_in(&mut h, "Value of condition 1", "85");
    type_in(&mut h, "Unit of condition 1", "°C");
    click(&mut h, "Add a condition");
    type_in(&mut h, "Name of condition 2", "temperature");
    type_in(&mut h, "Value of condition 2", "0012");
    assert!(is_off(&h, "Add the table") && says(&h, "Two conditions are named \"temperature\""));
    type_in(&mut h, "Name of condition 2", "board");
    type_in(&mut h, "Unit of condition 2", "V");
    assert!(is_off(&h, "Add the table") && says(&h, "its value is no number"));
    click(&mut h, "Remove condition 2");
    click(&mut h, "Add a condition");
    type_in(&mut h, "Name of condition 2", "board");
    type_in(&mut h, "Value of condition 2", "0012");
    type_in(&mut h, "Note of the entry", "after the rework");
    click(&mut h, "Add the table");
    let new = taken(&mut h);
    assert_eq!(new.conditions[0].says, ConditionSaysOwned::Number { value: 85.0, unit: text("°C") });
    assert_eq!(new.conditions[1].says, ConditionSaysOwned::Text(text("0012")));
    assert_eq!(new.note.as_str(), "after the rework");
}

#[test]
fn a_text_with_times_may_be_a_track() {
    let mut h = open("sweep.csv", sweep());
    assert!(is_off(&h, "As a track"));
    h.get_by_label("As a track").hover();
    h.run_steps(6);
    assert!(says(&h, "No column holds times"));
    let mut read = sweep();
    read.times = Some(TimesColumnOwned {
        column: Index::new(0),
        why: text("the column holds dates"),
        first: None,
    });
    let mut h = open("log.csv", read);
    click(&mut h, "As a track");
    click(&mut h, "Keep column 1");
    assert!(is_off(&h, "Make a track") && says(&h, "The column that holds the times is not kept"));
    click(&mut h, "Keep column 1");
    click(&mut h, "Make a track");
    assert_eq!(wish(&mut h), ImportWish::AsTrack(Box::new(sweep().choices)));
}

#[test]
fn the_size_it_adds_goes_by_the_columns_kept() {
    let mut h = open("sweep.csv", sweep());
    // a row is 12 characters of text and three numbers of 8 bytes: 8 KiB of text become 16 KiB
    assert!(says(&h, "It adds about 16.0 KiB to the project"));
    click(&mut h, "Keep column 1");
    assert!(says(&h, "It adds about 10.7 KiB to the project"));
}

#[test]
fn escape_ends_the_typing_first_and_then_closes() {
    let mut h = open("sweep.csv", sweep());
    type_in(&mut h, "Name of column 1", "load");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().wishes.is_empty());
    assert_eq!(value(&h, "Name of column 1"), "load");
    h.key_press(Key::Escape);
    h.run_steps(1);
    assert_eq!(wish(&mut h), ImportWish::Close);
}

#[test]
fn a_click_beside_the_window_loses_no_correction() {
    let beside = egui::pos2(5.0, 5.0);
    let click_beside = |h: &mut Open| {
        h.hover_at(beside);
        for pressed in [true, false] {
            let modifiers = Modifiers::NONE;
            h.event(egui::Event::PointerButton {
                pos: beside,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        h.run_steps(2);
    };
    let mut h = open("sweep.csv", sweep());
    click(&mut h, "Keep column 1");
    click_beside(&mut h);
    assert!(h.state().wishes.is_empty());
    let mut h = open("sweep.csv", sweep());
    click_beside(&mut h);
    assert_eq!(wish(&mut h), ImportWish::Close);
}

#[test]
fn a_choice_is_on_in_the_light_too() {
    let mut h = open_in(Theme::Light, source("sweep.csv"));
    answer(&mut h, Ok(sweep()));
    let chosen = |h: &Open, label: &str| h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True);
    assert!(chosen(&h, "Semicolon") && !chosen(&h, "Tab"));
    let crit = ve_theme::Tone::Crit.ink(&ve_theme::Tokens::of(&h.ctx, Theme::Light));
    assert!(sw_ui_testkit::writes_in(&h, "n/a", crit), "a refused cell stands out");
}

#[test]
fn the_window_in_the_dark() {
    let mut h = open("sweep.csv", sweep());
    h.remove_cursor();
    h.run_steps(3);
    h.snapshot_options("import_window", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_column_without_cells_or_a_reason_is_marked() {
    let mut columns: Vec<_> = (0..66).map(|at| column(&format!("ch{at}"), ColumnRoleOwned::Measured)).collect();
    columns[64].name = text("");
    let mut h = open("wide.csv", preview(columns));
    let marked = |h: &Open| h.query_all_by_label_contains("Check it: its cells are not shown below").count();
    assert_eq!(marked(&h), 0, "those in view were looked at");
    click(&mut h, "Go to column 65");
    assert_eq!(marked(&h), 1, "column 66; at column 65 its problem comes first");
    pick(&mut h, "Kind of column 66", "Text");
    assert_eq!(marked(&h), 0, "a person chose");
}

#[test]
fn the_size_goes_by_the_bytes_of_the_file() {
    let mut read = sweep();
    read.choices.encoding = CsvEncoding::Utf16Le;
    let h = open("sweep.csv", read);
    // a row is 24 bytes of UTF-16 and three numbers of 8 bytes
    assert!(says(&h, "It adds about 8.0 KiB to the project"));
}
