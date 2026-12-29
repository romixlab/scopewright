//! Made-up tables in one plot: what fits, what is read, how curves are lifted, and what a layout keeps.

use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, MemoryTable, Role, RowCount, TableSource, Unit, Values};
use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotData, PlotSpec, Scale, Side, Table, ValueRange};
use std::sync::Arc;
use sw_plot_curves::{
    ADDED_MAX, Added, Arranged, Axes, Curves, Edit, Found, KEPT_BYTES_MAX, Laid, Level, Lift, NotAPlot, Plan, Standing, Which, arrange,
    first_plot, from_kept, to_keep,
};

const COLD: &str = "data/runs/cold";
const HOT: &str = "data/runs/hot";

/// A table of columns of numbers, by name, unit, role and cells.
fn table(columns: Vec<(&str, &str, Role, Vec<f64>)>) -> Arc<dyn TableSource> {
    let heads = columns.iter().map(|(name, unit, role, _)| Column::number(name, unit).role(role.clone())).collect();
    let cells = columns.into_iter().map(|(.., cells)| Values::Numbers(cells)).collect();
    let held = HeldTable::new(Columns::new(heads).expect("columns"), Conditions::default(), cells).expect("a table");
    Arc::new(MemoryTable::new(held))
}

/// `level` from 1 to 4 V, and `output`, twice as high.
fn own() -> Arc<dyn TableSource> {
    table(vec![
        ("level", "V", Role::Independent, vec![1.0, 2.0, 3.0, 4.0]),
        ("output", "V", Role::Measured, vec![2.0, 4.0, 6.0, 8.0]),
    ])
}

/// Three rows in millivolts: `drive` was set, `output` has an error.
fn cold() -> Arc<dyn TableSource> {
    table(vec![
        ("output", "mV", Role::Measured, vec![-1000.0, 500.0, 2000.0]),
        ("noise", "mV", Role::ErrorOf("output".to_owned()), vec![10.0, 20.0, 30.0]),
        ("drive", "mV", Role::Independent, vec![1000.0, 2000.0, 3000.0]),
        ("load", "A", Role::Measured, vec![1.0, 2.0, 3.0]),
    ])
}

/// What the project has: [COLD] alone.
fn find(path: &str) -> Found {
    if path == COLD { Found::Open(cold()) } else { Found::Gone }
}

fn spec() -> PlotSpec {
    let output = CurveSpec {
        column: "output".to_owned(),
        side: Side::Left,
        drawn: Drawn::Line,
    };
    PlotSpec {
        across: Across::Column("level".to_owned()),
        curves: vec![output],
        ..PlotSpec::default()
    }
}

fn added(table: &str, column: &str, side: Side) -> Added {
    Added {
        table: table.to_owned(),
        column: column.to_owned(),
        across: None,
        side,
        drawn: Drawn::Line,
        is_hidden: false,
        lift: Lift::NONE,
    }
}

fn curves(all: Vec<Added>) -> Curves {
    let mut curves = Curves::default();
    for one in all {
        assert!(curves.add(one), "there is room");
    }
    curves
}

fn lift(factor: f64, shift: f64) -> Lift {
    Lift::new(factor, shift).expect("a scale above 0")
}

/// What the plot reads of `arranged`.
fn read(arranged: &Arranged) -> PlotData {
    let laid = arranged.laid.as_ref().expect("it is laid");
    let views = laid.tables.iter().map(|table| Table { name: "a table", source: &*table.view });
    let mut spec = spec();
    spec.curves.extend(arranged.specs.iter().cloned());
    PlotData::read(&views.collect::<Vec<_>>(), &spec, 400).expect("it is read")
}

fn laid(curves: &Curves) -> Laid {
    arrange(&own(), &spec(), curves, find).laid.expect("it is laid")
}

#[test]
fn a_curve_of_another_table_is_read_from_that_table_alone() {
    let arranged = arrange(&own(), &spec(), &curves(vec![added(COLD, "output", Side::Left)]), find);
    assert_eq!(arranged.standings, [Standing::Drawn]);
    let laid = arranged.laid.as_ref().expect("it is laid");
    assert!(!laid.is_plain());
    assert_eq!(laid.curves[1].key, "runs/cold, output");
    assert_eq!(laid.tables[1].across.as_deref(), Some("drive"), "it was set, and its unit goes with V");
    let data = read(&arranged);
    let [own, cold] = data.tables() else { panic!("two tables") };
    assert_eq!(own.curves()[0].numbers(), [2.0, 4.0, 6.0, 8.0]);
    assert!(own.curves()[1].numbers().iter().all(|value| value.is_nan()));
    assert!(cold.curves()[0].numbers().iter().all(|value| value.is_nan()));
    // in the unit of the axis
    assert_eq!(cold.across(), [1.0, 2.0, 3.0]);
    assert_eq!(cold.curves()[1].numbers(), [-1.0, 0.5, 2.0]);
    assert_eq!(cold.curves()[1].errors(), [0.01, 0.02, 0.03]);
}

#[test]
fn a_lift_moves_what_is_drawn_and_leaves_the_table() {
    let mut all = curves(vec![added(COLD, "output", Side::Left)]);
    all.set_lift(&Which::Added(0), lift(2.0, 500.0));
    all.set_lift(&Which::Own("output".to_owned()), lift(0.5, 0.0));
    let arranged = arrange(&own(), &spec(), &all, find);
    let data = read(&arranged);
    assert_eq!(data.tables()[0].curves()[0].numbers(), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(data.tables()[1].curves()[1].numbers(), [-1.5, 1.5, 4.5]);
    assert_eq!(data.tables()[1].curves()[1].errors(), [0.02, 0.04, 0.06], "a shift moves no error");
    let laid = arranged.laid.expect("it is laid");
    let plain = &laid.tables[1].plain;
    let page = plain.rows(&[ColumnIndex::new(0)], plain.all_rows()).expect("read");
    assert_eq!(page.numbers(ColumnIndex::new(0)), Some([-1000.0, 500.0, 2000.0].as_slice()));
}

#[test]
fn the_facts_of_a_lifted_column_are_those_of_its_lifted_cells() {
    for (factor, shift) in [(2.0, 0.0), (1.0, 5000.0), (1.0, -5000.0), (1.0, 200.0)] {
        let mut all = curves(vec![added(COLD, "output", Side::Left)]);
        all.set_lift(&Which::Added(0), lift(factor, shift));
        let laid = laid(&all);
        let view = &laid.tables[1].view;
        let at = view.columns().find("runs/cold, output").expect("it is a column");
        let page = view.rows(&[at], view.all_rows()).expect("read");
        let mut facts = eventfull_dataset::ColumnFacts::default();
        page.columns().iter().for_each(|(_, values)| facts.add(values));
        assert_eq!(view.facts(at).expect("read"), facts, "x {factor}, + {shift}");
        let empty = view.columns().find("output").expect("the own curve is empty here");
        assert_eq!(view.facts(empty).expect("read").missing, RowCount::new(3));
    }
}

#[test]
fn what_does_not_fit_says_why_and_is_not_drawn() {
    let mut hidden = added(COLD, "output", Side::Left);
    hidden.is_hidden = true;
    let all = curves(vec![
        added(COLD, "load", Side::Left),
        hidden,
        added(HOT, "output", Side::Left),
        added(COLD, "drift", Side::Left),
    ]);
    let arranged = arrange(&own(), &spec(), &all, find);
    assert_eq!(arranged.standings[0], Standing::Off("It is in A, the axis in V.".to_owned()));
    assert_eq!(arranged.standings[1..3], [Standing::Hidden, Standing::Gone]);
    assert!(matches!(&arranged.standings[3], Standing::Off(why) if why.contains("drift")));
    assert!(arranged.specs.is_empty());
    assert!(arranged.laid.expect("the own curve is laid").is_plain());
}

#[test]
fn the_first_curve_of_a_free_axis_gives_it_the_unit() {
    let all = curves(vec![added(COLD, "load", Side::Right), added(COLD, "output", Side::Right)]);
    let arranged = arrange(&own(), &spec(), &all, find);
    assert_eq!(arranged.standings, [Standing::Drawn, Standing::Off("It is in mV, the axis in A.".to_owned())]);
}

#[test]
fn a_menu_learns_why_a_table_or_a_column_is_off() {
    let axes = Axes::of(own().columns(), &spec());
    let volts = [Column::number("level", "V"), Column::number("output", "V")];
    assert_eq!(axes.refuses_table(Side::Left, &volts), None);
    let amperes = [Column::number("load", "A")];
    let why = axes.refuses_table(Side::Left, &amperes).expect("another unit");
    assert!(why.contains("goes with V"), "{why}");
    let why = axes.refuses_table(Side::Right, &amperes).expect("nothing lies across");
    assert!(why.contains("no column that goes with V"), "{why}");
    assert_eq!(
        axes.refuses_table(Side::Left, &[Column::label("note")]).as_deref(),
        Some("It has no column of numbers.")
    );
    assert_eq!(axes.takes_across(&volts).count(), 2);
    assert_eq!(axes.unit(Side::Left), Some(&Unit::from("V")));
}

#[test]
fn the_same_height_brings_the_highest_points_together() {
    let laid = laid(&curves(vec![added(COLD, "output", Side::Left)]));
    let leveled = laid.level(Level::SameHeight).expect("read");
    let own = (Which::Own("output".to_owned()), Lift::NONE);
    // 8 V over 2000 mV
    assert_eq!(leveled.lifts, [own, (Which::Added(0), lift(4.0, 0.0))]);
    assert!(leveled.stays.is_empty());
}

#[test]
fn stacked_curves_do_not_touch() {
    let mut all = curves(vec![added(COLD, "output", Side::Left)]);
    all.set_lift(&Which::Added(0), lift(2.0, 7.0));
    let leveled = laid(&all).level(Level::Stack).expect("read");
    assert_eq!(leveled.lifts[0], (Which::Own("output".to_owned()), Lift::NONE));
    let (_, up) = leveled.lifts[1];
    assert_eq!(up.factor(), 2.0, "its scale stays");
    // the lowest point, in volts, lies above the highest of the other
    assert!(up.of(-1000.0) / 1000.0 > 8.0);
    assert!(up.of(-1000.0) / 1000.0 < 9.0);
}

#[test]
fn a_column_across_is_not_lifted() {
    let mut spec = spec();
    spec.curves[0].column = "level".to_owned();
    let mut all = Curves::default();
    all.set_lift(&Which::Own("level".to_owned()), lift(3.0, 0.0));
    let laid = arrange(&own(), &spec, &all, find).laid.expect("it is laid");
    assert!(laid.is_plain());
    assert!(laid.level(Level::SameHeight).expect("read").lifts.is_empty());
}

#[test]
fn a_plot_kept_and_read_back_is_the_same() {
    let mut spec = spec();
    spec.bottom = AxisLook { scale: Scale::Log, range: Some(ValueRange { lo: 1.0, hi: 3.0 }) };
    let mut second = added(HOT, "output", Side::Right);
    (second.across, second.is_hidden, second.drawn) = (Some("drive".to_owned()), true, Drawn::Points);
    let mut all = curves(vec![added(COLD, "output", Side::Left), second]);
    all.set_lift(&Which::Own("output".to_owned()), lift(0.5, 0.0));
    all.set_lift(&Which::Added(0), lift(1.0, -200.0));
    let kept = to_keep(&spec, &all).expect("written");
    assert_eq!(from_kept(&kept).expect("read"), (spec, all));
}

#[test]
fn a_document_that_is_no_plot_is_refused_in_words() {
    assert!(matches!(from_kept("{"), Err(NotAPlot::Json(_))));
    assert!(matches!(from_kept(r#"{"plot":2,"curves":7}"#), Err(NotAPlot::Later)));
    let flat = r#"{"plot":1,"curves":[{"column":"output","side":"left","look":"line","factor":0}]}"#;
    assert!(matches!(from_kept(flat), Err(NotAPlot::Value(_))));
    assert!(matches!(from_kept(&" ".repeat(KEPT_BYTES_MAX + 1)), Err(NotAPlot::TooLong)));
    // one of an app that knew no scale
    let short = r#"{"plot":1,"across":"level","curves":[{"column":"output","side":"left","look":"line"}]}"#;
    assert_eq!(from_kept(short).expect("read"), (spec(), Curves::default()));
}

#[test]
fn curves_are_added_once_up_to_the_most() {
    let mut all = Curves::default();
    for number in 0..ADDED_MAX {
        assert!(all.add(added(COLD, &number.to_string(), Side::Left)));
    }
    assert!(!all.add(added(HOT, "output", Side::Left)), "there is no more room");
    all.remove(3);
    assert!(!all.add(added(COLD, "0", Side::Left)), "it is there already");
    assert!(all.add(added(HOT, "output", Side::Left)));
}

#[test]
fn a_lift_is_told_in_words() {
    let volts = Unit::from("mV");
    let told = [(0.5, 200.0, "x 0.5, + 200 mV"), (1.0, -3.0, "- 3 mV"), (1.0 / 3.0, 0.0, "x 0.3333")];
    for (factor, shift, text) in told {
        assert_eq!(lift(factor, shift).text(&volts).as_deref(), Some(text));
    }
    for (factor, shift) in [(0.0, 0.0), (-1.0, 0.0), (f64::NAN, 0.0), (1.0, f64::INFINITY)] {
        assert_eq!(Lift::new(factor, shift), None);
    }
}

/// A plan of `all`, laid out over [own] and [cold].
fn plan(all: Curves) -> Plan {
    let mut plan = Plan::of(all);
    plan.arrange(&own(), &spec(), find);
    plan
}

#[test]
fn a_plan_adds_changes_and_takes_out_a_curve() {
    let mut spec = spec();
    spec.left.range = Some(ValueRange { lo: 0.0, hi: 1.0 });
    let mut plan = plan(Curves::default());
    let mut curve = added(COLD, "output", Side::Left);
    assert!(plan.apply(Edit::Add(curve.clone()), &mut spec).is_none());
    assert_eq!(spec.left.range, None, "the axis fits the new curve");
    assert_eq!(plan.tables(), [COLD]);
    assert!(plan.arrange(&own(), &spec, find).is_some());
    assert_eq!(plan.standing(0), &Standing::Drawn);
    assert_eq!(plan.across_of(0), Some("drive"));
    assert_eq!(plan.laid_spec(&spec).curves.len(), 2);
    curve.is_hidden = true;
    plan.apply(Edit::Change(0, curve), &mut spec);
    assert!(plan.arrange(&own(), &spec, find).is_none(), "the own table alone is drawn as it is");
    assert_eq!(plan.standing(0), &Standing::Hidden);
    assert_eq!(plan.laid_spec(&spec), spec);
    plan.apply(Edit::Remove(0), &mut spec);
    assert!(plan.curves().is_empty());
}

#[test]
fn a_plan_levels_the_curves_it_was_asked_for_and_puts_them_back() {
    let mut spec = spec();
    let mut plan = plan(curves(vec![added(COLD, "output", Side::Left)]));
    assert_eq!(plan.level_off(Level::Stack, &spec), None);
    let (of, level) = plan.apply(Edit::Level(Level::SameHeight), &mut spec).expect("it reads the tables");
    let leveled = of.level(level).expect("read");
    assert!(plan.level(&of, Ok(leveled.clone()), &mut spec));
    assert_eq!(plan.curves().lift(&Which::Added(0)), lift(4.0, 0.0));
    plan.arrange(&own(), &spec, find);
    assert!(!plan.level(&of, Ok(leveled), &mut spec), "the curves changed since it was asked");
    plan.apply(Edit::Reset, &mut spec);
    assert!(!plan.curves().has_lifts());
}

#[test]
fn a_plan_says_why_nothing_is_levelled() {
    let mut spec = spec();
    let alone = plan(Curves::default());
    assert!(alone.level_off(Level::SameHeight, &spec).is_some_and(|why| why.contains("no axis has two curves")));
    let two = plan(curves(vec![added(COLD, "output", Side::Left)]));
    spec.left.scale = Scale::Log;
    assert!(two.level_off(Level::Stack, &spec).is_some_and(|why| why.contains("log axis")));
    assert_eq!(two.level_off(Level::SameHeight, &spec), None);
}

/// The columns of a summary: the name of each row, a condition and two numbers, the first with an error.
fn samples() -> Columns {
    let error = Role::ErrorOf("place".to_owned());
    Columns::new(vec![
        Column::label("Table"),
        Column::number("X", "µm").role(Role::Independent),
        Column::number("place", "mm"),
        Column::number("place error", "mm").role(error),
        Column::number("height", "V"),
    ])
    .expect("columns")
}

#[test]
fn a_table_of_samples_opens_as_points_over_their_names() {
    let columns = samples();
    let first = first_plot(&columns).expect("numbers to draw");
    assert_eq!(first.across, Across::Rows, "X is in no order");
    let curve = |column: &str, side| CurveSpec { column: column.to_owned(), side, drawn: Drawn::Points };
    assert_eq!(first.curves, [curve("place", Side::Left), curve("height", Side::Right)]);
    assert_eq!(first.check(&columns), Ok(()));
    let mut plan = plan(Curves::default());
    plan.keep(&first, &columns);
    assert_eq!(plan.kept(), "", "a layout keeps nothing of the plot a table opens with");
}

#[test]
fn any_other_table_opens_as_its_roles_say() {
    let boards = Columns::new(vec![Column::label("board"), Column::number("ripple", "mV")]).expect("columns");
    for columns in [own().columns(), &boards] {
        assert_eq!(first_plot(columns), PlotSpec::first(columns));
    }
}

#[test]
fn a_plan_keeps_what_differs_from_the_first_plot() {
    let own = own();
    let first = PlotSpec::first(own.columns()).expect("two columns");
    let mut plan = plan(Curves::default());
    plan.keep(&first, own.columns());
    assert_eq!(plan.kept(), "");
    plan.apply(Edit::Add(added(HOT, "output", Side::Left)), &mut first.clone());
    plan.arrange(&own, &first, find);
    assert_eq!(plan.left_out(), ["runs/hot, output is not drawn. Its table is gone from the project."]);
    plan.keep(&first, own.columns());
    let mut again = Plan::default();
    assert_eq!(again.read(plan.kept()), Some(first));
    assert_eq!(again.curves(), plan.curves());
}

#[test]
fn a_document_that_cannot_be_read_stays_until_the_plot_is_changed() {
    let own = own();
    let mut plan = Plan::default();
    assert_eq!(plan.read(r#"{"plot":2}"#), None);
    plan.keep(&spec(), own.columns());
    assert_eq!(plan.kept(), r#"{"plot":2}"#);
    assert!(plan.left_out()[0].contains("a later version of the app wrote it"));
    plan.changed(&spec());
    plan.keep(&spec(), own.columns());
    assert_ne!(plan.kept(), r#"{"plot":2}"#);
    assert!(plan.left_out().is_empty());
}

#[test]
fn a_lift_goes_with_the_curve_that_leaves() {
    let mut all = Curves::default();
    all.set_lift(&Which::Own("output".to_owned()), lift(2.0, 0.0));
    let mut plan = plan(all);
    plan.changed(&spec());
    assert!(plan.curves().has_lifts());
    plan.changed(&PlotSpec::default());
    assert!(!plan.curves().has_lifts());
}
