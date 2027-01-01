//! Tables overlaid.

use crate::tiles::{at, shown, sweep, table};
use egui::accesskit::Role;
use egui::{Event, Modifiers, MouseWheelUnit, TouchPhase, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{
    Column, ColumnIndex, Columns, Condition, Conditions, DatasetError, HeldTable, MemoryTable, Page, RowCount, RowIndex, TableSource,
    TableState, Values,
};
use eventfull_dataset_view::Across;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use sw_api::sw_api_types::DataPlaceOwned;
use sw_plot_ui::{FamilyView, OpenTable, Picked, PlotView};
use ww_api::prelude::MaxLen;

/// The load sweep at `celsius`, its last `without` rows cut off, with `conditions` added to its own.
fn cut(celsius: f64, without: u64, conditions: &[Condition]) -> HeldTable {
    let whole = MemoryTable::load_sweep(celsius);
    let columns = whole.columns().clone();
    let rows = RowIndex::new(0)..RowIndex::new(whole.row_count().get() - without);
    let page = whole.rows(&columns.places(), rows).expect("a table in memory reads");
    let cells = page.columns().iter().map(|(_, cells)| cells.clone()).collect();
    let own = whole.conditions().clone();
    let all = conditions
        .iter()
        .try_fold(own, |all, condition| all.with(condition.clone()))
        .expect("good conditions");
    HeldTable::new(columns, all, cells).expect("the cells fit their columns")
}

/// The load sweep at `celsius`, open under the name `name`.
fn at_celsius(name: &str, celsius: f64) -> OpenTable {
    table(name, MemoryTable::load_sweep(celsius))
}

/// The family of `table` among `others`, in a window.
fn family(table: OpenTable, others: Vec<OpenTable>) -> Harness<'static, FamilyView> {
    shown(move |reader| FamilyView::new(reader, table, &others).expect("a family"), FamilyView::ui)
}

/// Three load sweeps, opened at 9 °C.
fn three() -> Harness<'static, FamilyView> {
    family(at_celsius("a", 9.0), vec![at_celsius("b", 100.0), at_celsius("c", -20.0)])
}

/// Whether `table` is in a family with `others`.
fn is_offered(table: OpenTable, others: Vec<OpenTable>) -> bool {
    *shown(move |reader| FamilyView::new(reader, table, &others).is_some(), |_, _| {}).state()
}

fn click(h: &mut Harness<'_, FamilyView>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(4);
}

/// Chooses `option` in the list `list`.
fn choose(h: &mut Harness<'_, FamilyView>, list: &str, option: &str) {
    click(h, Role::Button, list);
    click(h, Role::Button, option);
}

fn is_off(h: &Harness<'_, FamilyView>, role: Role, label: &str) -> bool {
    h.get_by_role_and_label(role, label).accesskit_node().is_disabled()
}

/// The name of the first curve's column.
fn first_curve(h: &Harness<'_, FamilyView>) -> String {
    let spec = h.state().plot().and_then(PlotView::spec).expect("a plot");
    spec.curves.first().expect("a curve").column.clone()
}

/// The drive that a table of a test lies on.
#[derive(Default)]
struct Drive {
    /// Every read fails.
    is_away: AtomicBool,
    /// Every read of the column `efficiency` fails.
    is_torn: AtomicBool,
    /// How many of the last rows are not written yet.
    unwritten: AtomicU64,
    /// More rows may come.
    is_written_to: AtomicBool,
    /// How many rows the table says to have beside those it gives.
    claimed: AtomicU64,
}

/// A load sweep on a drive that a test takes away and brings back, or that is still written to.
struct Unsteady {
    held: MemoryTable,
    drive: Arc<Drive>,
}

/// The load sweep at `celsius` on `drive`.
fn on_drive(celsius: f64, drive: &Arc<Drive>) -> OpenTable {
    table("on_drive", Unsteady { held: MemoryTable::load_sweep(celsius), drive: Arc::clone(drive) })
}

impl TableSource for Unsteady {
    fn columns(&self) -> &Columns {
        self.held.columns()
    }

    fn conditions(&self) -> &Conditions {
        self.held.conditions()
    }

    fn row_count(&self) -> RowCount {
        let written = self.held.row_count().get() - self.drive.unwritten.load(Ordering::Relaxed);
        RowCount::new(written + self.drive.claimed.load(Ordering::Relaxed))
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        if self.drive.is_away.load(Ordering::Relaxed) {
            return Err(DatasetError::Damaged("the drive is away".to_owned()));
        }
        let torn = self.held.columns().find("efficiency")?;
        if self.drive.is_torn.load(Ordering::Relaxed) && columns.contains(&torn) {
            return Err(DatasetError::Damaged("the column is torn".to_owned()));
        }
        let end = rows.end.min(RowIndex::new(self.row_count().get()));
        self.held.rows(columns, rows.start..end)
    }

    fn state(&self) -> TableState {
        if self.drive.is_written_to.load(Ordering::Relaxed) {
            TableState::Growing
        } else {
            TableState::Finished
        }
    }
}

#[test]
fn the_condition_names_the_family_and_orders_its_tables_as_numbers() {
    let h = three();
    assert_eq!(h.state().title(), "Overlay by temperature");
    assert_eq!(h.state().legends(), ["-20 °C", "9 °C", "100 °C"], "as texts 100 would come before 9");
    for legend in ["-20 °C", "9 °C", "100 °C"] {
        assert!(!is_off(&h, Role::CheckBox, legend));
    }
}

#[test]
fn two_conditions_that_differ_are_both_named() {
    let supply = |volts| [Condition::number("supply", volts, "V")];
    let h = family(
        table("a", cut(85.0, 0, &supply(12.0))),
        vec![table("b", cut(25.0, 0, &supply(12.0))), table("c", cut(85.0, 0, &supply(14.0)))],
    );
    assert_eq!(h.state().title(), "Overlay by temperature and supply");
    assert_eq!(h.state().legends(), ["25 °C, 12 V", "85 °C, 12 V", "85 °C, 14 V"]);
    h.get_by_label("These tables differ in more than one condition: temperature and supply.");
}

#[test]
fn tables_that_differ_in_more_than_conditions_are_not_offered() {
    let load = || at_celsius("a", 25.0);
    assert!(!is_offered(load(), vec![sweep()]), "other columns");
    assert!(!is_offered(load(), vec![]), "alone");
    assert!(!is_offered(load(), vec![load()]), "a list that names the table itself");
    assert!(is_offered(load(), vec![load(), sweep(), at_celsius("b", 85.0)]));
    let h = family(load(), vec![load(), sweep(), at_celsius("b", 85.0)]);
    assert_eq!(h.state().legends(), ["25 °C", "85 °C"]);
}

#[test]
fn tables_of_one_legend_are_told_apart_by_their_paths() {
    let h = family(at_celsius("a", 25.0), vec![at_celsius("again", 25.0), at_celsius("b", 85.0)]);
    assert_eq!(h.state().legends(), ["25 °C (data/a)", "25 °C (data/again)", "85 °C"]);
}

#[test]
fn tables_of_one_path_are_told_apart_by_their_place() {
    let mut attached = at_celsius("a", 25.0);
    attached.at.place = DataPlaceOwned::Attached(MaxLen::new("lab".to_owned()).expect("a short name"));
    let h = family(at_celsius("a", 25.0), vec![attached, at_celsius("b", 85.0)]);
    assert_eq!(h.state().legends(), ["25 °C (data/a)", "25 °C (data/a in lab)", "85 °C"]);
}

#[test]
fn tables_whose_paths_are_cut_to_the_same_text_are_numbered() {
    let long = |end: &str| at_celsius(&format!("{}{end}", "x".repeat(70)), 25.0);
    let h = family(long("a"), vec![long("b"), long("c")]);
    let [first, second, third] = h.state().legends() else {
        panic!("three tables, not {:?}", h.state().legends());
    };
    assert!(first.ends_with("…)"), "{first}");
    assert_eq!(*second, format!("{first} #2"));
    assert_eq!(*third, format!("{first} #3"));
}

#[test]
fn a_legend_shows_what_would_hide_in_it() {
    let board = |name: &str| table(name, cut(25.0, 0, &[Condition::text("board", name)]));
    let h = family(board("B1"), vec![table("x", cut(25.0, 0, &[Condition::text("board", "B2\u{202e}")]))]);
    assert_eq!(h.state().title(), "Overlay by board");
    assert_eq!(h.state().legends().len(), 2);
    assert!(h.state().legends().iter().all(|legend| !legend.contains('\u{202e}')));
    assert!(h.state().legends().iter().any(|legend| legend.contains("\\u{202e}")));
}

#[test]
fn a_tick_takes_a_table_off_and_brings_it_back() {
    let mut h = three();
    click(&mut h, Role::CheckBox, "9 °C");
    assert_eq!(h.state().legends(), ["-20 °C", "100 °C"]);
    // the first of the legend is the table the plot is made for
    click(&mut h, Role::CheckBox, "-20 °C");
    assert_eq!(h.state().legends(), ["100 °C"]);
    click(&mut h, Role::CheckBox, "100 °C");
    assert!(h.state().plot().is_none());
    h.get_by_label("Tick a table to draw it.");
    click(&mut h, Role::CheckBox, "9 °C");
    assert_eq!(h.state().legends(), ["9 °C"]);
}

#[test]
fn the_ticks_stand_in_the_chart_and_stay_while_it_is_zoomed() {
    let mut h = three();
    let place = |h: &Harness<'_, FamilyView>| h.get_by_role_and_label(Role::CheckBox, "9 °C").rect();
    let (before, chart) = (place(&h), crate::tiles::areas(&h)[0]);
    assert!(chart.contains_rect(before), "{before} in {chart}");
    zoom_across(&mut h);
    assert_eq!(place(&h), before, "a zoom does not move the legend");
}

#[test]
fn the_curves_of_a_family_have_one_look_for_all_its_tables() {
    let mut h = three();
    click(&mut h, Role::Button, "Curves");
    click(&mut h, Role::Button, "Curve output voltage");
    click(&mut h, Role::Button, "Points");
    let spec = h.state().plot().and_then(PlotView::spec).expect("a plot");
    assert_eq!(spec.curves[0].drawn, eventfull_dataset_view::Drawn::Points);
}

#[test]
fn a_space_on_a_tick_takes_the_table_off() {
    let mut h = three();
    h.get_by_role_and_label(Role::CheckBox, "9 °C").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert_eq!(h.state().legends(), ["-20 °C", "100 °C"]);
}

#[test]
fn each_other_table_is_shown_as_its_difference_to_the_one_chosen() {
    let mut h = three();
    assert!(is_off(&h, Role::Button, "Reference"), "nothing is compared yet");
    assert_eq!(first_curve(&h), "output voltage");
    click(&mut h, Role::RadioButton, "Difference");
    assert_eq!(first_curve(&h), "output voltage, difference");
    assert_eq!(h.state().legends(), ["-20 °C", "100 °C"], "to the table it was opened for");
    assert!(is_off(&h, Role::CheckBox, "9 °C"), "the reference can't leave");
    h.get_by_label("Reference read linear between rows");

    choose(&mut h, "Reference", "Compare to 100 °C");
    assert_eq!(h.state().legends(), ["-20 °C", "9 °C"]);
    choose(&mut h, "Column", "loss (W)");
    assert_eq!(first_curve(&h), "loss, difference");
    click(&mut h, Role::CheckBox, "9 °C");
    assert_eq!(h.state().legends(), ["-20 °C"]);
    click(&mut h, Role::CheckBox, "9 °C");
    assert_eq!(h.state().legends(), ["-20 °C", "9 °C"]);

    click(&mut h, Role::RadioButton, "Overlay");
    assert_eq!(h.state().legends(), ["-20 °C", "9 °C", "100 °C"]);
    assert_eq!(first_curve(&h), "output voltage", "the overlay looks as it did");
}

/// What lies across.
fn across(h: &Harness<'_, FamilyView>) -> Across {
    h.state().plot().and_then(PlotView::spec).expect("a plot").across.clone()
}

#[test]
fn each_mode_looks_as_it_did_also_with_another_table_first() {
    let mut h = three();
    let load = Across::Column("load current".to_owned());
    click(&mut h, Role::Button, "Across: load current (A)");
    click(&mut h, Role::Button, "Rows in order");
    assert_eq!(across(&h), Across::Rows);
    // the first of the legend is the table the plot is made for
    click(&mut h, Role::CheckBox, "-20 °C");
    assert_eq!(across(&h), Across::Rows);

    click(&mut h, Role::RadioButton, "Difference");
    assert_eq!(across(&h), load, "it has a look of its own");
    click(&mut h, Role::RadioButton, "Overlay");
    assert_eq!(across(&h), Across::Rows);

    click(&mut h, Role::RadioButton, "Difference");
    click(&mut h, Role::Button, "Across: load current (A)");
    click(&mut h, Role::Button, "Rows in order");
    choose(&mut h, "Reference", "Compare to 100 °C");
    assert_eq!(h.state().legends(), ["9 °C"]);
    assert_eq!(across(&h), Across::Rows);
}

#[test]
fn a_zoom_stays_with_another_table_first_only_where_the_units_are_the_same() {
    let made = |name: &str, celsius: f64, unit: &str| {
        let set = Column::number("load current", unit).role(eventfull_dataset::Role::Independent);
        let columns = Columns::new(vec![set, Column::number("loss", "W")]).expect("two columns");
        let conditions = Conditions::new(vec![Condition::number("temperature", celsius, "°C")]).expect("a condition");
        let cells = vec![Values::Numbers(vec![1.0, 2.0, 3.0]), Values::Numbers(vec![1.0, 4.0, 9.0])];
        table(name, HeldTable::new(columns, conditions, cells).expect("three rows"))
    };
    let mut h = family(made("a", -20.0, "mA"), vec![made("b", 25.0, "A"), made("c", 85.0, "A")]);
    let range = |h: &Harness<'_, FamilyView>| h.state().plot().and_then(PlotView::spec).expect("a plot").bottom.range;
    zoom_across(&mut h);
    assert!(range(&h).is_some());
    click(&mut h, Role::CheckBox, "-20 °C");
    assert_eq!(range(&h), None, "a range in mA is not one in A");

    zoom_across(&mut h);
    let zoomed = range(&h);
    assert!(zoomed.is_some());
    click(&mut h, Role::CheckBox, "25 °C");
    assert_eq!(range(&h), zoomed);
}

/// Turns the wheel over the axis across.
fn zoom_across(h: &mut Harness<'_, FamilyView>) {
    let strip = h.get_by_label("Bottom axis").rect().center();
    h.hover_at(strip);
    h.run_steps(4);
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(20);
}

#[test]
fn a_difference_shares_the_rows_picked_in_its_table_and_leaves_the_columns() {
    let mut h = three();
    let mut picked = Picked::default();
    picked.add_rows(RowIndex::new(3)..RowIndex::new(4));
    // the loss, which stands at another place in a difference
    picked.columns.push(ww_si::Index::new(2));
    picked.clone().give(&h.ctx, &at("data/c"));
    click(&mut h, Role::RadioButton, "Difference");
    h.get_by_label("1 row picked.");
    assert_eq!(Picked::of(&h.ctx, &at("data/c")), picked);
}

#[test]
fn rows_beyond_the_ends_of_the_reference_are_counted_in_words() {
    let mut h = family(table("a", cut(25.0, 4, &[])), vec![at_celsius("b", 85.0), table("c", cut(60.0, 3, &[]))]);
    click(&mut h, Role::RadioButton, "Difference");
    h.get_by_label("60 °C: 1 row has a value beyond the ends of 25 °C and no difference.");
    h.get_by_label("85 °C: 4 rows have values beyond the ends of 25 °C and no difference.");
    choose(&mut h, "Reference", "Compare to 85 °C");
    assert!(h.query_by_label_contains("beyond the ends").is_none(), "the longest one has every value");
}

#[test]
fn a_table_that_cannot_be_read_says_so_and_the_others_stay() {
    let drive = Arc::new(Drive::default());
    drive.is_away.store(true, Ordering::Relaxed);
    let away = on_drive(-20.0, &drive);
    let mut torn = MemoryTable::load_sweep(85.0);
    torn.break_at(RowIndex::new(3));
    let mut h = family(at_celsius("a", 25.0), vec![away, table("torn", torn), at_celsius("b", 60.0)]);
    assert_eq!(h.state().legends(), ["25 °C", "60 °C"]);
    h.get_by_label_contains("-20 °C can't be read: damaged: the drive is away");
    h.get_by_label_contains("85 °C can't be read: damaged: row 3 can't be read");

    drive.is_away.store(false, Ordering::Relaxed);
    click(&mut h, Role::Button, "Read again");
    assert_eq!(h.state().legends(), ["-20 °C", "25 °C", "60 °C"], "the drive is back");
    assert!(h.query_by_label_contains("the drive is away").is_none());

    click(&mut h, Role::RadioButton, "Difference");
    assert_eq!(h.state().legends(), ["-20 °C", "60 °C"]);
    h.get_by_label_contains("85 °C has no difference to 25 °C: damaged: row 3 can't be read");
    choose(&mut h, "Reference", "Compare to 85 °C");
    h.get_by_label_contains("85 °C, the reference, can't be read: damaged: row 3 can't be read");
    assert!(h.state().plot().is_none());
}

#[test]
fn a_column_that_no_table_can_be_read_in_leaves_the_way_to_another_one() {
    let drive = Arc::new(Drive::default());
    drive.is_torn.store(true, Ordering::Relaxed);
    let hot = Unsteady { held: MemoryTable::load_sweep(85.0), drive: Arc::clone(&drive) };
    let mut h = family(on_drive(25.0, &drive), vec![table("hot", hot)]);
    click(&mut h, Role::Button, "Across: load current (A)");
    click(&mut h, Role::Button, "efficiency (%)");
    h.get_by_label_contains("25 °C can't be read: damaged: the column is torn");
    h.get_by_label_contains("85 °C can't be read: damaged: the column is torn");

    click(&mut h, Role::Button, "Across: efficiency (%)");
    click(&mut h, Role::Button, "load current (A)");
    assert!(h.query_by_label_contains("the column is torn").is_none());
    assert_eq!(h.state().legends(), ["25 °C", "85 °C"]);
}

#[test]
fn rows_added_since_a_comparison_are_told_and_read_on_request() {
    let drive = Arc::new(Drive::default());
    drive.unwritten.store(4, Ordering::Relaxed);
    let mut h = family(on_drive(25.0, &drive), vec![at_celsius("b", 85.0)]);
    click(&mut h, Role::RadioButton, "Difference");
    h.get_by_label_contains("85 °C: 4 rows have values beyond the ends of 25 °C");
    assert!(is_off(&h, Role::Button, "Read again"));

    drive.unwritten.store(0, Ordering::Relaxed);
    h.run_steps(2);
    h.get_by_label_contains("Rows were added since the tables were compared.");
    click(&mut h, Role::Button, "Read again");
    assert!(h.query_by_label_contains("Rows were added").is_none());
    assert!(h.query_by_label_contains("beyond the ends").is_none());
    assert_eq!(h.state().legends(), ["85 °C"]);
}

/// How long the window sleeps when nothing happens.
fn next_frame(h: &mut Harness<'_, FamilyView>) -> Duration {
    // the frames that tooltips and fades take
    h.run_steps(120);
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

#[test]
fn differences_are_looked_at_again_only_while_a_table_grows() {
    let drive = Arc::new(Drive::default());
    let look = Duration::from_millis(250);
    let mut h = family(on_drive(25.0, &drive), vec![at_celsius("b", 85.0)]);
    click(&mut h, Role::RadioButton, "Difference");
    assert!(next_frame(&mut h) > look, "no row can come");
    drive.is_written_to.store(true, Ordering::Relaxed);
    assert!(next_frame(&mut h) <= look, "rows may come while no hand moves");
}

#[test]
fn a_table_of_too_many_rows_is_not_compared_and_says_what_to_do() {
    let drive = Arc::new(Drive::default());
    drive.claimed.store(8_000_000, Ordering::Relaxed);
    let mut h = family(at_celsius("a", 25.0), vec![on_drive(85.0, &drive), at_celsius("b", 60.0)]);
    click(&mut h, Role::RadioButton, "Difference");
    assert_eq!(h.state().legends(), ["60 °C"]);
    h.get_by_label_contains("more than 8000000 rows together. Untick some and read again");
    assert!(!is_off(&h, Role::Button, "Read again"));
}

#[test]
fn reading_again_is_off_while_everything_was_read() {
    let h = three();
    assert!(is_off(&h, Role::Button, "Read again"));
}

#[test]
fn of_more_than_32_tables_the_others_are_counted_and_named() {
    let others = (0..39).map(|celsius| at_celsius(&format!("t{celsius}"), f64::from(celsius))).collect();
    let mut h = family(at_celsius("own", 39.0), others);
    assert_eq!(h.state().legends().len(), 32);
    assert_eq!(h.state().legends().first().map(String::as_str), Some("0 °C"));
    assert_eq!(h.state().legends().last().map(String::as_str), Some("39 °C"), "the one it was opened for");
    assert!(h.query_by_label("38 °C").is_none());
    click(&mut h, Role::Button, "32 of 40 tables");
    click(&mut h, Role::Button, "Curves, 8 further tables");
    click(&mut h, Role::Button, "8 further tables");
    h.get_by_label("31 °C");
    h.get_by_label("38 °C");
}

/// `count` conditions named after `of`, the same in every table that has them.
fn many(of: &str, count: u32) -> Vec<Condition> {
    (0..count).map(|number| Condition::number(&format!("{of} {number}"), 1.0, "")).collect()
}

#[test]
fn a_table_that_brings_too_many_conditions_of_its_own_is_counted_and_not_drawn() {
    let other = table("b", cut(60.0, 0, &many("b", 40)));
    let mut h = family(table("a", cut(25.0, 0, &many("a", 40))), vec![other, at_celsius("c", 85.0)]);
    assert_eq!(h.state().legends().len(), 2, "{:?}", h.state().legends());
    click(&mut h, Role::Button, "2 of 3 tables");
    click(&mut h, Role::Button, "Curves, 1 further table");
    click(&mut h, Role::Button, "1 further table");
    h.get_by_label_contains("1 of them have no name here");
}

#[test]
fn many_tables_of_many_conditions_are_not_all_held_against_each_other() {
    let of = |celsius: u32| table(&format!("t{celsius}"), cut(f64::from(celsius), 0, &many("setting", 60)));
    // 62 conditions a table, so 66 tables have 4092
    let mut h = family(of(0), (1..70).map(of).collect());
    assert_eq!(h.state().legends().len(), 32);
    click(&mut h, Role::Button, "32 of 70 tables");
    click(&mut h, Role::Button, "Curves, 38 further tables");
    click(&mut h, Role::Button, "38 further tables");
    h.get_by_label_contains("4 of them have no name here");
}

#[test]
fn without_a_column_that_was_set_there_is_no_difference() {
    let made = |name: &str, celsius| {
        let columns = Columns::new(vec![Column::label("board"), Column::number("ripple", "mV")]).expect("two columns");
        let conditions = Conditions::new(vec![Condition::number("temperature", celsius, "°C")]).expect("a condition");
        let cells = vec![Values::Texts(vec![Some("B1".into())]), Values::Numbers(vec![11.4])];
        table(name, HeldTable::new(columns, conditions, cells).expect("one row"))
    };
    let h = family(made("a", 25.0), vec![made("b", 85.0)]);
    assert_eq!(h.state().title(), "Overlay by temperature");
    assert!(is_off(&h, Role::RadioButton, "Difference"));
}
