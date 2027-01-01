//! The rows of a table tile.

use crate::tiles::{at, shown, sweep, table};
use egui::accesskit::Role as Does;
use egui::{DragAndDrop, Event, Key, Modifiers, OutputCommand, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{
    Cell, Column, ColumnIndex, ColumnKind, Columns, Conditions, DatasetError, Date, MemoryTable, Page, Role, RowCount, RowIndex,
    TableSource, TableState, Values,
};
use eventfull_dataset_view::{ColumnLimit, Limits};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_data_ui::{RowsView, TableTile};
use sw_fields_ui::DraggedField;
use sw_plot_ui::{OpenTable, Picked};

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

/// A table of any length whose cells are computed: `step` and its double, `twice` in V. It grows and breaks on demand
/// and remembers what was read.
struct Long {
    columns: Columns,
    conditions: Conditions,
    rows: AtomicU64,
    is_growing: AtomicBool,
    is_broken: AtomicBool,
    read: Mutex<Vec<Range<u64>>>,
}

impl Long {
    fn new(rows: u64, is_growing: bool) -> Arc<Self> {
        let columns = vec![Column::number("step", "").role(Role::Independent), Column::number("twice", "V")];
        Arc::new(Self {
            columns: Columns::new(columns).expect("two columns"),
            conditions: Conditions::default(),
            rows: AtomicU64::new(rows),
            is_growing: AtomicBool::new(is_growing),
            is_broken: AtomicBool::new(false),
            read: Mutex::new(Vec::new()),
        })
    }

    fn read(&self) -> Vec<Range<u64>> {
        self.read.lock().expect("no reader panicked").clone()
    }
}

impl TableSource for Long {
    fn columns(&self) -> &Columns {
        &self.columns
    }

    fn conditions(&self) -> &Conditions {
        &self.conditions
    }

    fn row_count(&self) -> RowCount {
        RowCount::new(self.rows.load(Ordering::SeqCst))
    }

    fn state(&self) -> TableState {
        if self.is_growing.load(Ordering::SeqCst) {
            TableState::Growing
        } else {
            TableState::Finished
        }
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        let rows = rows.start.get()..rows.end.get().min(self.row_count().get());
        self.read.lock().expect("no reader panicked").push(rows.clone());
        if self.is_broken.load(Ordering::SeqCst) {
            return Err(DatasetError::Damaged("the disk is gone".to_owned()));
        }
        let cells = |column: &ColumnIndex| {
            let numbers = rows.clone().map(|row| row as f64 * f64::from(column.get() + 1));
            (*column, Values::Numbers(numbers.collect()))
        };
        Page::new(rows.clone().map(RowIndex::new).collect(), columns.iter().map(cells).collect())
    }
}

/// The rows of `long`.
fn long_rows(long: &Arc<Long>) -> Harness<'static, RowsView> {
    rows_of(OpenTable::new(at("data/long"), Arc::clone(long) as Arc<dyn TableSource>))
}

fn rows_of(table: OpenTable) -> Harness<'static, RowsView> {
    let mut h = shown(|reader| RowsView::new(reader, table), RowsView::ui);
    h.run_steps(4);
    h
}

fn picked(h: &Harness<'_, impl Sized>, name: &str) -> Vec<Range<u64>> {
    let picked = Picked::of(&h.ctx, &at(&format!("data/{name}")));
    picked.rows().iter().map(|stretch| stretch.start.get()..stretch.end.get()).collect()
}

/// Has the rows scroll to what is picked.
fn go(h: &mut Harness<'_, impl Sized>) {
    h.run_steps(2);
    h.get_by_label("Go to the picked rows").click();
    h.run_steps(6);
}

/// Picks rows as the plot does.
fn pick(h: &Harness<'_, impl Sized>, name: &str, rows: Range<u64>) {
    let mut picked = Picked::default();
    picked.add_rows(RowIndex::new(rows.start)..RowIndex::new(rows.end));
    picked.give(&h.ctx, &at(&format!("data/{name}")));
}

fn wheel(h: &mut Harness<'_, impl Sized>, delta: Vec2) {
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    });
    h.run_steps(20);
}

fn drag(h: &mut Harness<'_, impl Sized>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from.lerp(to, 0.5));
    h.hover_at(to);
    h.run_steps(1);
}

/// The text copied in one of the next frames.
fn copied(h: &mut Harness<'_, impl Sized>) -> Option<String> {
    (0..6).find_map(|_| {
        h.step();
        h.output().platform_output.commands.iter().find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
    })
}

#[test]
fn a_head_has_the_unit_and_says_the_role() {
    let mut h = rows_of(sweep());
    for head in ["row", "gain (dB)", "phase (°)", "coherence"] {
        h.get_by_label(head);
    }
    h.get_by_label("frequency (Hz)").hover();
    h.run_steps(8);
    h.get_by_label_contains("Set by whoever measured");
    h.get_by_label("401 rows");
}

#[test]
fn the_digits_of_a_column_stand_under_each_other() {
    let h = rows_of(sweep());
    let (first, second) = (h.get_by_label("100.000").rect(), h.get_by_label("102.329").rect());
    assert!((first.right() - second.right()).abs() < 0.5, "{first} {second}");
}

#[test]
fn a_missing_cell_says_so() {
    let mut h = rows_of(sweep());
    assert_eq!(h.query_all_by_label("missing").count(), 0);
    pick(&h, "sweep", 40..41);
    h.run_steps(2);
    h.get_by_label("Go to the picked rows").click();
    h.run_steps(4);
    h.get_by_label("row 41, picked");
    assert_eq!(h.query_all_by_label("missing").count(), 2, "the gain and the phase");
}

#[test]
fn a_million_rows_cost_the_pages_in_view_and_one_on_each_side() {
    let long = Long::new(1_000_000, false);
    let mut h = long_rows(&long);
    assert_eq!(long.read(), [0..128, 128..256]);
    h.get_by_label("1 000 000 rows");
    h.get_by_label("row 1").hover();
    h.key_press(Key::End);
    h.run_steps(6);
    h.get_by_label("row 1000000");
    h.get_by_label("1999998");
    assert_eq!(long.read().get(2..), Some(&[999_936..1_000_000, 999_808..999_936][..]));
    h.run_steps(10);
    assert_eq!(long.read().len(), 4, "a view that rests reads nothing");
}

#[test]
fn the_wheel_and_the_bar_move_the_rows() {
    let mut h = long_rows(&Long::new(1_000_000, false));
    h.get_by_label("row 1").hover();
    wheel(&mut h, vec2(0.0, -200.0));
    assert!(h.query_by_label("row 1").is_none());
    h.get_by_label("row 13");
    let bar = h.get_by_label("Scroll the rows").rect();
    drag(&mut h, bar.center_top() + vec2(0.0, 2.0), bar.center_bottom());
    h.drop_at(bar.center_bottom());
    h.run_steps(6);
    h.get_by_label("row 1000000");
}

#[test]
fn a_press_on_the_thumb_moves_no_row_before_it_is_dragged() {
    let mut h = long_rows(&Long::new(1_000_000, false));
    pick(&h, "long", 500_000..500_001);
    h.run_steps(2);
    h.get_by_label("Go to the picked rows").click();
    h.run_steps(4);
    let place = h.get_by_label("row 500001, picked").rect();
    // Beside the middle of the thumb, which is in the middle of the bar.
    let press = h.get_by_label("Scroll the rows").rect().center() + vec2(0.0, 3.0);
    h.hover_at(press);
    h.drag_at(press);
    h.run_steps(3);
    assert_eq!(h.get_by_label("row 500001, picked").rect(), place, "pressed");
    h.hover_at(press + vec2(0.0, 20.0));
    h.run_steps(3);
    assert!(h.query_by_label("row 500001, picked").is_none(), "dragged");
    h.drop_at(press + vec2(0.0, 20.0));
    h.run_steps(2);
}

#[test]
fn a_page_that_reads_well_later_no_longer_says_that_it_failed() {
    let long = Long::new(100, true);
    long.is_broken.store(true, Ordering::SeqCst);
    let mut h = long_rows(&long);
    h.get_by_label_contains("Rows 0 to 99 can't be read");
    long.is_broken.store(false, Ordering::SeqCst);
    long.rows.store(110, Ordering::SeqCst);
    h.run_steps(8);
    assert_eq!(h.query_all_by_label("········").count(), 0, "the rows are there");
    assert!(h.query_by_label_contains("can't be read").is_none());
}

#[test]
fn rows_that_cannot_be_read_keep_their_place_and_say_why() {
    let long = Long::new(1_000, false);
    long.is_broken.store(true, Ordering::SeqCst);
    let mut h = long_rows(&long);
    h.get_by_label_contains("Rows 0 to 127 can't be read");
    assert!(h.query_all_by_label("········").count() > 4, "a mark as wide as a cell");
    let asked = long.read().len();
    h.run_steps(10);
    assert_eq!(long.read().len(), asked, "it is not asked for again in every frame");
    let head = h.get_by_label("twice (V)").rect();
    long.is_broken.store(false, Ordering::SeqCst);
    h.get_by_label("Read again").click();
    h.run_steps(8);
    assert!(h.query_by_label_contains("can't be read").is_none());
    assert_eq!(h.query_all_by_label("········").count(), 0);
    assert_eq!(h.get_by_label("twice (V)").rect().left(), head.left(), "the columns did not move");
}

#[test]
fn a_click_picks_shift_extends_and_ctrl_adds() {
    let mut h = rows_of(sweep());
    h.get_by_label("row 3").click();
    h.run_steps(2);
    assert_eq!(picked(&h, "sweep"), [2..3]);
    h.get_by_label("row 6").click_modifiers(Modifiers::SHIFT);
    h.run_steps(4);
    assert_eq!(picked(&h, "sweep"), [2..6]);
    h.get_by_label("4 rows picked");
    h.get_by_label("row 10").click_modifiers(CTRL);
    h.run_steps(4);
    assert_eq!(picked(&h, "sweep"), [2..6, 9..10]);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(picked(&h, "sweep").is_empty());
}

#[test]
fn the_arrow_keys_go_on_from_the_picked_row() {
    let mut h = rows_of(sweep());
    h.get_by_label("row 3").click();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(picked(&h, "sweep"), [3..4]);
    h.key_press_modifiers(CTRL, Key::A);
    h.run_steps(3);
    assert_eq!(picked(&h, "sweep"), [0..401]);
}

#[test]
fn rows_picked_in_the_plot_show_here_and_are_found() {
    let mut h = long_rows(&Long::new(1_000_000, false));
    h.get_by_label("Go to the picked rows").click();
    h.run_steps(2);
    h.get_by_label("row 1");
    pick(&h, "long", 700_000..700_003);
    h.run_steps(2);
    h.get_by_label("3 rows picked");
    h.get_by_label("Go to the picked rows").click();
    h.run_steps(6);
    for row in 700_000..700_003 {
        h.get_by_label(&format!("row {}, picked", row + 1));
    }
    h.get_by_label("row 700004");
}

#[test]
fn picking_goes_on_from_what_the_plot_picked_last() {
    let mut h = rows_of(sweep());
    h.get_by_label("row 3").click();
    h.run_steps(2);
    pick(&h, "sweep", 5..7);
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(picked(&h, "sweep"), [5..7], "the arrow scrolls and drops nothing");
    h.key_press(Key::Home);
    h.run_steps(2);
    h.get_by_label("row 10").click_modifiers(Modifiers::SHIFT);
    h.run_steps(2);
    assert_eq!(picked(&h, "sweep"), [5..10], "not from row 2");
}

#[test]
fn the_first_of_new_picks_is_gone_to_first() {
    let mut h = long_rows(&Long::new(1_000_000, false));
    pick(&h, "long", 700_000..700_003);
    go(&mut h);
    h.get_by_label("row 700001, picked");
    let mut both = Picked::default();
    for rows in [300_000..300_002, 800_000..800_001] {
        both.add_rows(RowIndex::new(rows.start)..RowIndex::new(rows.end));
    }
    both.give(&h.ctx, &at("data/long"));
    go(&mut h);
    h.get_by_label("row 300001, picked");
    go(&mut h);
    h.get_by_label("row 800001, picked");
}

#[test]
fn a_growing_table_is_followed_only_at_its_end() {
    let long = Long::new(3, true);
    let mut h = long_rows(&long);
    h.get_by_label("still written");
    long.rows.store(500, Ordering::SeqCst);
    h.run_steps(6);
    h.get_by_label("row 500").hover();
    h.key_press(Key::PageUp);
    h.run_steps(4);
    assert!(h.query_by_label("row 500").is_none());
    let place = h.get_by_label("row 461").rect();
    long.rows.store(900, Ordering::SeqCst);
    h.run_steps(6);
    h.get_by_label("900 rows");
    assert_eq!(h.get_by_label("row 461").rect(), place, "what is read does not jump");
    h.key_press(Key::End);
    h.run_steps(4);
    long.rows.store(901, Ordering::SeqCst);
    long.is_growing.store(false, Ordering::SeqCst);
    h.run_steps(6);
    h.get_by_label("row 901");
    h.get_by_label("1800");
    assert!(h.query_by_label("still written").is_none());
}

/// A table of twenty columns, too many for the window.
fn wide() -> OpenTable {
    let columns = (0..20).map(|number| Column::number(&format!("column {number:02}"), "V")).collect();
    let mut wide = MemoryTable::growing(Columns::new(columns).expect("twenty columns")).expect("a table");
    wide.push(&[Cell::Number(1.0); 20]).expect("a row");
    wide.end(TableState::Finished);
    table("wide", wide)
}

#[test]
fn columns_without_room_fold_under_one_button_and_come_back() {
    let mut h = rows_of(wide());
    h.get_by_label("column 00 (V)");
    assert!(h.query_by_label("column 10 (V)").is_none());
    h.get_by_label_contains("columns folded").click();
    h.run_steps(4);
    h.get_by_label("column 10 (V)").click();
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("column 10 (V)").count(), 2, "its head and its line in the list");
}

#[test]
fn a_hidden_column_is_shown_again_from_the_list() {
    let mut h = rows_of(sweep());
    h.get_by_label("Columns");
    h.get_by_label("gain (dB)").click_secondary();
    h.run_steps(4);
    h.get_by_label("Hide").click();
    h.run_steps(4);
    assert!(h.query_by_label("gain (dB)").is_none());
    h.get_by_label("1 column folded").click();
    h.run_steps(4);
    h.get_by_label("gain (dB)").click();
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("gain (dB)").count(), 2, "its head and its line in the list");
}

#[test]
fn a_head_is_dragged_out_as_its_column() {
    let mut h = rows_of(sweep());
    let head = h.get_by_label("gain (dB)").rect().center();
    drag(&mut h, head, egui::pos2(450.0, 595.0));
    let dragged = DragAndDrop::payload::<DraggedField>(&h.ctx).expect("a column is dragged");
    assert_eq!(dragged.column(), Some((&at("data/sweep"), "gain")));
}

#[test]
fn the_picked_rows_are_copied_with_their_heads() {
    let columns = vec![Column::label("board"), Column::number("ripple", "mV")];
    let mut boards = MemoryTable::growing(Columns::new(columns).expect("two columns")).expect("a table");
    for (board, ripple) in [("B1", 11.5), ("=HYPERLINK(1)", -2.0), ("B3", 7.0)] {
        boards.push(&[Cell::Text(board), Cell::Number(ripple)]).expect("a row");
    }
    boards.end(TableState::Finished);
    let mut h = rows_of(table("boards", boards));
    h.get_by_label("row 1").click();
    h.run_steps(2);
    h.get_by_label("row 2").click_modifiers(Modifiers::SHIFT);
    h.run_steps(4);
    h.event(Event::Copy);
    let text = "board\tripple (mV)\nB1\t11.5\n'=HYPERLINK(1)\t-2\n";
    assert_eq!(copied(&mut h).as_deref(), Some(text));
    h.run_steps(2);
    h.get_by_label("Copied 2 rows.");
}

#[test]
fn dates_choices_and_texts_of_a_stranger_are_readable() {
    let choices: Arc<[Arc<str>]> = Arc::from([Arc::from("pass"), Arc::from("fail")]);
    let columns = vec![
        Column::new("tested", ColumnKind::Date),
        Column::new("verdict", ColumnKind::Choice(choices)),
        Column::new("remark", ColumnKind::Text),
    ];
    let mut tests = MemoryTable::growing(Columns::new(columns).expect("three columns")).expect("a table");
    let row = [
        Cell::Date(Date::from_raw(86_400_000_000_000)),
        Cell::Text("fail"),
        Cell::Text("a\u{202e}b"),
    ];
    tests.push(&row).expect("a row");
    tests.push(&[Cell::Missing; 3]).expect("a row");
    let h = rows_of(table("tests", tests));
    h.get_by_label("1970-01-02");
    h.get_by_label("fail");
    h.get_by_label(&sw_panels::shown("a\u{202e}b"));
    assert_eq!(h.query_all_by_label("missing").count(), 3);
}

/// Needs the check of the limits ([Checked](sw_plot_ui::Checked)).
#[test]
fn a_row_outside_a_limit_is_marked_with_a_word() {
    let limit = ColumnLimit::new("efficiency", Some(95.0), None).expect("a limit");
    let limits = Limits { columns: vec![limit], ..Limits::default() };
    let mut h = rows_of(table("load", MemoryTable::load_sweep(25.0)).with_limits(limits));
    h.run_steps(4);
    h.get_by_label("2 of 24 outside");
    assert_eq!(h.query_all_by_label_contains(", outside").count(), 2);
}

#[test]
fn the_split_is_dragged_and_either_side_folds_away() {
    let mut h = shown(|reader| TableTile::new(reader, sweep()), TableTile::ui);
    h.run_steps(4);
    let before = h.get_by_label("row 1").rect();
    let handle = h.get_by_label("Resize the plot and the rows").rect().center();
    drag(&mut h, handle, handle - vec2(0.0, 100.0));
    h.drop_at(handle - vec2(0.0, 100.0));
    h.run_steps(4);
    let after = h.get_by_label("row 1").rect();
    assert!((before.top() - after.top() - 100.0).abs() < 2.0, "{before} {after}");

    for (side, has_chart, has_rows) in [
        ("Rows alone", false, true),
        ("Chart alone", true, false),
        ("Chart and rows", true, true),
    ] {
        h.get_by_role_and_label(Does::RadioButton, side).click();
        h.run_steps(4);
        assert_eq!(h.query_by_label("Plot of sweep").is_some(), has_chart, "{side}");
        assert_eq!(h.query_by_label("row 1").is_some(), has_rows, "{side}");
    }
    assert!((h.get_by_label("row 1").rect().top() - after.top()).abs() < 2.0, "the line stands where it was");
}

/// Where the button `name` of the bar over the tile stands.
fn button(h: &Harness<'_, TableTile>, role: Does, name: &str) -> Rect {
    h.get_by_role_and_label(role, name).rect()
}

#[test]
fn no_button_of_the_bar_moves_or_goes_when_a_side_is_folded() {
    let mut h = shown(|reader| TableTile::new(reader, sweep()), TableTile::ui);
    h.run_steps(4);
    let names = [
        (Does::Button, "Chart"),
        (Does::Button, "Steps"),
        (Does::Button, "Add a curve of another table"),
        (Does::Button, "Same height"),
        (Does::Button, "Fit all"),
        (Does::CheckBox, "Fine lines"),
        (Does::RadioButton, "Rows alone"),
        (Does::Button, "Export\u{2026}"),
    ];
    let places = |h: &Harness<'_, TableTile>| names.map(|(role, name)| button(h, role, name));
    let before = places(&h);
    for side in ["Rows alone", "Chart alone", "Chart and rows"] {
        h.get_by_role_and_label(Does::RadioButton, side).click();
        h.run_steps(4);
        assert_eq!(places(&h), before, "{side}");
    }
    h.get_by_role_and_label(Does::RadioButton, "Rows alone").click();
    h.run_steps(4);
    assert!(h.get_by_label("Fine lines").accesskit_node().is_disabled());
    h.get_by_label("Fine lines").hover();
    h.run_steps(8);
    assert!(h.query_all_by_label_contains("the chart is folded. Show it first").next().is_some());
}

#[test]
fn a_narrow_tile_folds_groups_into_menus_and_keeps_every_button_in_reach() {
    let mut h = shown(|reader| TableTile::new(reader, sweep()), TableTile::ui);
    h.set_size(vec2(260.0, 600.0));
    h.run_steps(6);
    assert!(h.query_by_label("Same height").is_none(), "it is in the menu of its group");
    h.get_by_role_and_label(Does::Button, "Heights").click();
    h.run_steps(4);
    h.get_by_role_and_label(Does::Button, "Same height");
    h.key_press(Key::Escape);
    h.run_steps(4);
    h.get_by_role_and_label(Does::Button, "Chart or rows").click();
    h.run_steps(4);
    h.get_by_role_and_label(Does::Button, "Chart alone").click();
    h.run_steps(4);
    assert!(h.query_by_label("row 1").is_none());
}

#[test]
fn a_button_of_the_bar_is_pressed_by_the_keyboard() {
    let mut h = shown(|reader| TableTile::new(reader, sweep()), TableTile::ui);
    h.run_steps(4);
    h.get_by_role_and_label(Does::RadioButton, "Chart alone").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(4);
    assert!(h.query_by_label("row 1").is_none());
}
