//! Tables that a script writes and reads, and recipes it runs (DATA-9, DATA-20).

use crate::checks::on_bench;
use crate::gate::{Bench, Dies, agent, person};
use crate::run;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, DataRowOwned, EntryQueryOwned, EntrySort, EntryStateOwned, KindFilter, RowPick, RowQueryOwned};
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_script::{Args, FakeHost, FaultKind, HostError, Op, Steps, Value, effects};
use sw_script_api::{ScriptRunStateOwned, Scripts as _};
use sw_settings::ScriptsSettings;
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// A table of a load and what was measured at it.
const MADE: &str = r#"
let t = data.table("efficiency", [
    #{ name: "load", unit: "A" },
    #{ name: "efficiency", unit: "%" },
    #{ name: "verdict", kind: "Text" },
]);
"#;

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn map<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Map(fields.map(|(name, value)| (name.to_owned(), value)).into())
}

fn list<const N: usize>(items: [Value; N]) -> Value {
    Value::List(items.into())
}

fn number(value: f64) -> Value {
    map([("Number", Value::Float(value))])
}

/// The field `name` of the map `of`.
#[track_caller]
fn field<'v>(of: &'v Value, name: &str) -> &'v Value {
    let Value::Map(fields) = of else {
        panic!("a map with `{name}`: {of:?}")
    };
    let found = fields.iter().find(|(known, _)| known == name);
    &found.unwrap_or_else(|| panic!("no `{name}` in {of:?}")).1
}

/// The items of a list.
#[track_caller]
fn items(of: &Value) -> &[Value] {
    let Value::List(items) = of else { panic!("a list: {of:?}") };
    items
}

/// The arguments of each call of `path`, by their names.
fn sent(host: &FakeHost, path: &str) -> Vec<Value> {
    let calls = host.calls().into_iter().filter(|call| call.path == path);
    calls
        .filter_map(|call| match call.op {
            Op::Call(Args::Named(args)) => Some(Value::Map(args)),
            _ => None,
        })
        .collect()
}

/// The paths of the commands called, in order.
fn paths(host: &FakeHost) -> Vec<String> {
    host.calls().into_iter().map(|call| call.path).collect()
}

/// The cells of each row sent, call by call.
fn rows(host: &FakeHost) -> Vec<Vec<Vec<Value>>> {
    let of = |call: &Value| {
        items(field(field(call, "cells"), "Rows"))
            .iter()
            .map(|row| items(field(row, "cells")).to_vec())
            .collect()
    };
    sent(host, "data.append").iter().map(of).collect()
}

/// Runs [MADE] and then `text` on a host that answers with nothing.
fn after_made(text: &str) -> (Arc<FakeHost>, Result<(), sw_script::Fault>) {
    let host = Arc::new(FakeHost::default());
    let ran = run(&format!("{MADE}{text}"), &host);
    (host, ran)
}

/// The error of [MADE] and then `text`.
#[track_caller]
fn refused(text: &str) -> String {
    let (host, ran) = after_made(text);
    assert!(rows(&host).is_empty(), "no row is added: {text}");
    ran.expect_err(text).message
}

#[test]
fn a_table_is_made_with_its_columns_and_conditions() {
    let host = Arc::new(FakeHost::default());
    let script = r#"
        let t = data.table("buck/efficiency", [
            #{ name: "load", unit: "A" },
            #{ name: "loss", unit: "W" },
            #{ name: "verdict", kind: #{ Choice: ["pass", "fail"] } },
            #{ name: "set", unit: "V", role: "Label" },
        ], #{ conditions: #{ board: "B3", input: q("12 V") }, note: "first run", replace: true });
        print(t.path);
    "#;
    run(script, &host).expect("it runs");
    assert_eq!(host.lines(), ["data/buck/efficiency"]);
    let calls = sent(&host, "data.create");
    let new = field(&calls[0], "new");
    assert_eq!(field(new, "path"), &text("data/buck/efficiency"));
    assert_eq!(field(new, "note"), &text("first run"));
    assert_eq!(field(new, "replace"), &Value::Flag(true));
    let columns = items(field(field(field(new, "shape"), "Table"), "columns"));
    let roles: Vec<_> = columns.iter().map(|column| field(column, "role").clone()).collect();
    assert_eq!(roles, ["Independent", "Measured", "Label", "Label"].map(text));
    assert_eq!(field(&columns[0], "unit"), &text("A"));
    assert_eq!(field(&columns[0], "kind"), &text("Number"));
    let conditions = items(field(new, "conditions"));
    let named = |name: &str| conditions.iter().find(|one| field(one, "name") == &text(name)).expect("the condition");
    assert_eq!(field(named("board"), "says"), &map([("Text", text("B3"))]));
    let input = map([("value", Value::Float(12.0)), ("unit", text("V"))]);
    assert_eq!(field(named("input"), "says"), &map([("Number", input)]));
}

#[test]
fn a_row_is_given_in_order_as_a_list_or_by_names() {
    let (host, ran) = after_made(
        r#"
        t.row(q("500 mA"), q("91.5 %"), "pass");
        t.row([q("1 A"), (), "fail"]);
        t.row(#{ verdict: "pass", load: q("2 A") });
        print(t.len());
        "#,
    );
    ran.expect("it runs");
    let verdict = |said: &str| map([("Text", text(said))]);
    let missing = || text("Missing");
    assert_eq!(
        rows(&host),
        [
            [[number(0.5), number(91.5), verdict("pass")]],
            [[number(1.0), missing(), verdict("fail")]],
            [[number(2.0), missing(), verdict("pass")]],
        ]
    );
    assert_eq!(host.lines(), ["3"]);
}

/// Each value that does not fit its column is refused before anything is sent, with the column's name.
#[test]
fn a_cell_that_does_not_fit_its_column_is_refused() {
    for (row, why) in [
        (r#"t.row(0.5, q("91 %"), "pass");"#, "column `load`: it is in A: write the number with its unit"),
        (r#"t.row(q("5 V"), q("91 %"), "pass");"#, "column `load`"),
        (r#"t.row(q("5 A"), q("91 %"), 7);"#, "column `verdict`: it takes a text"),
        (r#"t.row(q("5 A"), q("91 %"));"#, "it has 3 cells (load, efficiency, verdict), not 2"),
        (r#"t.row(#{ amps: q("5 A") });"#, "there is no column `amps`"),
        // the first of the list fits
        (r#"t.rows([[q("5 A"), (), "pass"], [5, (), "pass"]]);"#, "row 1 of the list"),
    ] {
        let said = refused(row);
        assert!(said.contains(why), "{row}: {said}");
        assert!(said.contains("data/efficiency"), "it names the table: {said}");
    }
}

#[test]
fn many_rows_go_in_few_calls() {
    let host = Arc::new(FakeHost::default());
    let script = r#"
        let t = data.table("count", [#{ name: "n" }]);
        let all = [];
        for n in 0..2500 { all.push([n]); }
        t.rows(all);
        print(t.len());
    "#;
    run(script, &host).expect("it runs");
    let sent = rows(&host);
    assert_eq!(sent.iter().map(Vec::len).collect::<Vec<_>>(), [1000, 1000, 500]);
    assert_eq!(sent[2][499], [number(2499.0)]);
    assert_eq!(host.lines(), ["2500"]);
}

/// However the script ends, each table it made is finished once, after `on_end`.
#[test]
fn a_table_is_finished_however_the_script_ends() {
    let row = r#"t.row(q("1 A"), (), "pass");"#;
    let finished = map([("path", text("data/efficiency"))]);
    for (way, end) in [
        ("by itself", String::new()),
        ("by the script", "t.finish(); t.finish();".to_owned()),
        ("after an error", "throw \"latched\";".to_owned()),
        ("after a row in on_end", format!("on_end(|| {{ {row} }});")),
    ] {
        let (host, ran) = after_made(&format!("{row} {end}"));
        assert_eq!(ran.is_err(), way == "after an error", "{way}: {ran:?}");
        assert_eq!(sent(&host, "data.finish"), [finished.clone()], "{way}");
        assert_eq!(paths(&host).last().map(String::as_str), Some("data.finish"), "{way}");
    }
}

#[test]
fn a_stop_finishes_the_table() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(10_000));
    let fault = run(&format!("{MADE} loop {{ }}"), &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped);
    assert_eq!(sent(&host, "data.finish").len(), 1);
}

#[test]
fn a_table_that_was_not_made_is_not_finished() {
    let host = Arc::new(FakeHost::default());
    host.answer("data.create", Err(HostError::Failed("it exists".to_owned())));
    let fault = run(MADE, &host).expect_err("it is refused");
    assert!(fault.message.contains("it exists"), "{fault}");
    assert_eq!(paths(&host), ["data.create"]);
}

#[test]
fn a_column_is_read_over_all_its_pages_with_its_unit() {
    let host = Arc::new(FakeHost::default());
    let info = |name: &str, unit: &str| map([("column", map([("name", text(name)), ("unit", text(unit))]))]);
    let described = |columns: Value, next: Value| map([("columns", columns), ("next", next)]);
    host.answer("data.describe", Ok(described(list([info("load", "A")]), text("1"))));
    host.answer("data.describe", Ok(described(list([info("ripple", "mV")]), Value::Unit)));
    let row = |cell: Value| map([("cells", list([cell]))]);
    let page = |rows: Value, next: Value| map([("rows", rows), ("next", next)]);
    host.answer("data.rows", Ok(page(list([row(number(12.0)), row(text("Missing"))]), text("2 row"))));
    host.answer("data.rows", Ok(page(list([row(number(14.0))]), Value::Unit)));
    run(
        r#"let r = data.column("ripple", "ripple"); print(r.len()); print(r[0] < r[2]); print(r[1] == ()); print(r[2]);"#,
        &host,
    )
    .expect("it runs");
    assert_eq!(host.lines(), ["3", "true", "true", "14 mV"]);
    let asked = sent(&host, "data.rows");
    let from: Vec<_> = asked.iter().map(|call| field(field(call, "query"), "from").clone()).collect();
    assert_eq!(from, [text("0 row"), text("2 row")]);
    assert_eq!(field(field(field(&asked[0], "query"), "at"), "path"), &text("data/ripple"));
}

#[test]
fn a_column_that_is_not_there_is_told() {
    let (_, ran) = after_made(r#"t.column("loss");"#);
    assert!(ran.expect_err("no such column").message.contains("`data/efficiency` has no column `loss`"));
}

#[test]
fn the_tables_are_listed_over_all_pages() {
    let host = Arc::new(FakeHost::default());
    let page = |path: &str, next: Value| map([("entries", list([map([("path", text(path))])])), ("next", next)]);
    host.answer("data.list", Ok(page("data/a", text("data/a"))));
    host.answer("data.list", Ok(page("data/b", Value::Unit)));
    run("for path in data.tables() { print(path); }", &host).expect("it runs");
    assert_eq!(host.lines(), ["data/a", "data/b"]);
    assert_eq!(field(&sent(&host, "data.list")[1], "after"), &text("data/a"));
}

#[test]
fn a_plot_has_a_curve_for_each_column_and_an_axis_for_each_unit() {
    let host = Arc::new(FakeHost::default());
    let script = r#"
        let t = data.table("x", [#{ name: "load", unit: "A" }, #{ name: "in", unit: "W" }, #{ name: "out", unit: "W" }, #{ name: "eff", unit: "%" }]);
        t.plot();
        t.plot("load", ["in", "out", "eff"]);
    "#;
    run(script, &host).expect("it runs");
    let calls = sent(&host, "data.plot");
    assert_eq!(field(&calls[0], "plot"), &Value::Unit, "the roles of the columns choose");
    let plot = field(&calls[1], "plot");
    assert_eq!(field(plot, "across"), &map([("Column", text("load"))]));
    let sides: Vec<_> = items(field(plot, "curves")).iter().map(|curve| field(curve, "side").clone()).collect();
    assert_eq!(sides, ["Left", "Left", "Right"].map(text));
}

/// An answer of a recipe that goes on.
fn working() -> Value {
    map([("Working", map([("job", Value::Integer(7))]))])
}

#[test]
fn a_recipe_is_waited_for_and_gives_what_it_made() {
    let host = Arc::new(FakeHost::default());
    host.answer("data.recipes.run", Ok(Value::Integer(7)));
    host.answer("data.recipes.tried", Ok(working()));
    host.answer("data.recipes.tried", Ok(working()));
    let kept = map([("paths", list([text("data/fit"), text("data/fit-report")]))]);
    host.answer("data.recipes.tried", Ok(map([("Kept", kept)])));
    let script = r#"
        let from = now();
        for path in data.run_recipe("smooth-and-fit", "efficiency", "fit", #{ replace: true }) { print(path); }
        print(now() - from);
    "#;
    run(script, &host).expect("it runs");
    assert_eq!(host.lines(), ["data/fit", "data/fit-report", "60 ms"], "20 ms, then 40 ms");
    let calls = sent(&host, "data.recipes.run");
    let new = field(&calls[0], "new");
    let project = |path: &str| map([("place", text("Project")), ("path", text(path))]);
    assert_eq!(field(new, "recipe"), &map([("Kept", project("data/smooth-and-fit"))]));
    assert_eq!(field(new, "table"), &project("data/efficiency"));
    assert_eq!(field(new, "path"), &text("data/fit"));
    assert_eq!(field(new, "replace"), &Value::Flag(true));
    assert!(sent(&host, "session.jobs.cancel").is_empty(), "it ended by itself");
}

#[test]
fn a_recipe_on_many_tables_gives_what_each_came_to() {
    let host = Arc::new(FakeHost::default());
    let of = |table, went| map([("table", text(table)), ("went", went)]);
    let failed = of("data/b", map([("Failed", map([("says_why", text("too few rows"))]))]));
    let kept = map([("summary", text("data/all")), ("tables", list([failed]))]);
    host.answer("data.recipes.tried", Ok(map([("Series", kept)])));
    let script = r#"
        let more = #{ results: "each", bands: [#{ name: "D", place: 1350.0 }], ratios_to: 1580.0 };
        let made = data.run_recipe_on_each("usual", ["a", "data/b"], "all", more);
        print(made.summary);
        for one in made.tables { print(one.table + ": " + one.went.Failed.says_why); }
    "#;
    run(script, &host).expect("it runs");
    assert_eq!(host.lines(), ["data/all", "data/b: too few rows"]);
    let calls = sent(&host, "data.recipes.run_each");
    let new = field(&calls[0], "new");
    let project = |path: &str| map([("place", text("Project")), ("path", text(path))]);
    assert_eq!(field(new, "tables"), &list([project("data/a"), project("data/b")]));
    assert_eq!((field(new, "path"), field(new, "results")), (&text("data/all"), &text("data/each")));
    let matching = field(new, "matching");
    assert_eq!(field(matching, "bands"), &list([map([("name", text("D")), ("place", Value::Float(1350.0))])]));
    assert_eq!((field(matching, "tolerance"), field(matching, "ratios_to")), (&Value::Unit, &Value::Float(1580.0)));
}

#[test]
fn a_recipe_given_in_the_script_runs_too() {
    let host = Arc::new(FakeHost::default());
    host.answer("data.recipes.tried", Ok(map([("Kept", map([("paths", list([]))]))])));
    run(r#"data.run_recipe(#{ steps: [] }, "a", "b");"#, &host).expect("it runs");
    let calls = sent(&host, "data.recipes.run");
    assert_eq!(field(field(&calls[0], "new"), "recipe"), &map([("Given", map([("steps", list([]))]))]));
}

#[test]
fn a_recipe_that_fails_ends_the_script_with_its_reason() {
    let host = Arc::new(FakeHost::default());
    host.answer("data.recipes.tried", Err(HostError::Failed("step 2: too few rows".to_owned())));
    let fault = run(r#"data.run_recipe("r", "a", "b");"#, &host).expect_err("it failed");
    assert!(fault.message.contains("step 2: too few rows"), "{fault}");
}

#[test]
fn a_stop_cancels_the_recipe() {
    let host = Arc::new(FakeHost::default());
    host.answer("data.recipes.run", Ok(Value::Integer(7)));
    host.answer("data.recipes.tried", Err(HostError::Stopped));
    let fault = run(r#"data.run_recipe("r", "a", "b");"#, &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped);
    assert_eq!(sent(&host, "session.jobs.cancel"), [map([("job", Value::Integer(7))])]);
}

#[test]
fn a_wrong_use_says_what_is_taken() {
    for (script, why) in [
        (r#"data.table("a", [#{ nme: "x" }]);"#, "a column has no `nme`"),
        (r#"data.table("a", ["x"]);"#, "the columns are a list of maps"),
        (r#"data.table("a", [#{ name: "x" }], #{ notes: "" });"#, "there is no option `notes`"),
        (r#"data.table(5, [#{ name: "x" }]);"#, "a table is named by a text"),
        (r#"data.run_recipe_on_each("r", "a", "b");"#, "the tables are a list of their names"),
        (r#"data.run_recipe_on_each("r", ["a"], "b", #{ band: 1 });"#, "there is no option `band`"),
    ] {
        let host = Arc::new(FakeHost::default());
        let fault = run(script, &host).expect_err(script);
        assert!(fault.message.contains(why), "{script}: {fault}");
        assert!(host.calls().is_empty(), "nothing is called: {script}");
    }
}

/// The check names the commands that a function is made of, so the list before a first run has them.
#[test]
fn the_functions_are_listed_as_the_commands_they_call() {
    for (script, called) in [
        (MADE, vec!["data.append", "data.create", "data.finish"]),
        (
            r#"let d = data; d.table("a", [#{ name: "x" }]);"#,
            vec!["data.append", "data.create", "data.finish"],
        ),
        (r#"data.run_recipe("r", "a", "b");"#, vec!["data.recipes.run", "session.jobs.cancel"]),
        (r#"data.run_recipe_on_each("r", ["a"], "b");"#, vec!["data.recipes.run_each", "session.jobs.cancel"]),
        (r#"data.column("a", "x"); data.tables();"#, vec![]),
        (
            r#"data.table("a", [#{ name: "x" }]).plot();"#,
            vec!["data.append", "data.create", "data.finish", "data.plot"],
        ),
    ] {
        let found = on_bench(script);
        let risky = effects::risky(&found.calls);
        assert_eq!(risky.iter().map(|path| &**path).collect::<Vec<_>>(), called, "{script}");
        assert!(found.calls.iter().all(|call| call.path.is_some()), "each is named: {script}: {found:?}");
    }
}

/// Runs in the app: the person's rows are in the project, and the table is finished.
#[test]
fn a_persons_script_leaves_a_finished_table_in_the_project() {
    let bench = Bench::new();
    let script = format!("{MADE} t.row(q(\"1 A\"), q(\"91 %\"), \"pass\"); print(t.column(\"load\")[0]); print(data.tables());");
    let run = bench.start(&person(), &script, true).expect("it starts");
    let ended = bench.ended(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{:?}", bench.lines(run));
    let lines = bench.lines(run);
    assert_eq!(lines[0], "1 A");
    assert!(lines[1].contains("data/efficiency"), "{lines:?}");
    let at = DataRefOwned {
        place: DataPlaceOwned::Project,
        path: DataPathOwned(MaxLen::new("data/efficiency".to_owned()).expect("a path")),
    };
    block_on(bench.served.data().describe(&person(), at, None)).expect("it is there");
    let query = EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: Some(KindFilter::Datasets),
        text: None,
        sort: EntrySort::Path,
    };
    let page = block_on(bench.served.data().list(&person(), query, None)).expect("it is listed");
    let made: Vec<_> = page.entries.iter().map(|entry| (entry.path.0.as_str(), entry.by, &entry.state)).collect();
    assert_eq!(made, [("data/efficiency", ended.actor, &EntryStateOwned::Whole)], "under the script's own name");
}

/// A script of an agent has the rights of the agent: what is no edit of the project stays refused to it.
#[test]
fn an_agents_script_keeps_the_agents_bounds() {
    let bench = Bench::new();
    let run = bench.start(&agent(), &format!("{MADE} t.row(q(\"1 A\"), (), \"pass\");"), true).expect("it starts");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Done, "{:?}", bench.lines(run));
    let outside = r#"data.open_outside(#{ place: "Project", path: "data/efficiency" });"#;
    let run = bench.start(&agent(), outside, true).expect("it starts");
    let ended = bench.ended(run);
    assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "{ended:?}");
}

/// The rows of the table `name` of the example data, put into a new project by the person's click.
fn example_rows(name: &str) -> Vec<DataRowOwned> {
    let bench = Bench::new();
    let example = block_on(sw_commands::put_example_data(&bench.commands.caller())).expect("it starts");
    assert_eq!(example.first.0.as_str(), "data/example/converter");
    let ended = bench.ended(example.run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{:?}", bench.lines(example.run));
    let mut rows = Vec::new();
    let mut from = Index::new(0);
    loop {
        let query = RowQueryOwned {
            at: DataRefOwned {
                place: DataPlaceOwned::Project,
                path: DataPathOwned(MaxLen::new(format!("data/example/{name}")).expect("a path")),
            },
            columns: MaxLen::new(Vec::new()).expect("all of them"),
            from,
            to: None,
            pick: RowPick::Every,
        };
        let page = block_on(bench.served.data().rows(&person(), query)).expect("the rows");
        rows.extend(page.rows.into_inner());
        match page.next {
            Some(next) => from = next,
            None => return rows,
        }
    }
}

/// The example data needs no answer beside the click, and no PC makes other tables of it.
#[test]
fn the_example_data_is_the_same_each_time() {
    for (name, count) in [("converter", 16), ("spectrum", 401)] {
        let rows = example_rows(name);
        assert_eq!(rows.len(), count, "{name}");
        assert_eq!(rows, example_rows(name), "{name}");
    }
}

/// An example that ends early is told with the reason, and no script of it stands in the way of the next click.
#[test]
fn an_example_that_ends_early_says_why_and_leaves_no_script() {
    let bench = Bench::new();
    bench.commands.use_scripts(Arc::new(Dies), ScriptsSettings::default());
    let refused = block_on(sw_commands::put_example_data(&bench.commands.caller())).expect_err("its process ended");
    assert!(format!("{refused:?}").contains("the process ended"), "{refused:?}");
    assert!(block_on(bench.served.scripts().list(&person())).expect("readable").is_empty());
}

#[test]
fn the_example_data_is_refused_beside_a_script_of_its_name() {
    let bench = Bench::new();
    let caller = bench.commands.caller();
    let example = block_on(sw_commands::put_example_data(&caller)).expect("it starts");
    bench.ended(example.run);
    block_on(sw_commands::put_example_data(&caller)).expect_err("it is there");
    assert_eq!(block_on(bench.served.scripts().list(&person())).expect("readable").len(), 1, "the first one stays");
}
