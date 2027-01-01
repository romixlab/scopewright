//! The example scripts and the blocks of the guide: each checks clean, and each example does what its first lines say.
//!
//! A program that needs only the dongle runs through the gate at the mock. One that works on recorded data runs on a
//! [FakeHost], whose answers the test gives. Those that make items, the analyses and the decoders, are in [made].

mod made;

use futures_lite::future::block_on;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api_types::SessionTime;
use sw_commands::{Commands, Served};
use sw_mock_portwright::{MockPortwright, Scene};
use sw_script::{Args, FakeHost, HostError, Op, Value, fake_table};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _, Severity,
};
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_quantity::parse_quantity;
use ww_si::{Ampere, Index, Nanos};

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// How many examples there are.
const EXAMPLES: usize = 35;
/// Most lines of the guide.
const GUIDE_LINES_MAX: usize = 200;

fn domain() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sw_script")
}

fn read(path: &str) -> String {
    let path = domain().join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} is read: {error}", path.display()))
}

/// The text of the example `name`.
fn example(name: &str) -> String {
    read(&format!("examples/{name}.rhai"))
}

/// What `text` is used as, by the function it has.
fn use_of(text: &str) -> ScriptUse {
    if text.contains("fn feed(") {
        ScriptUse::Decoder
    } else if text.contains("fn analyse(") {
        ScriptUse::Analysis
    } else if text.contains("fn show(") {
        ScriptUse::Look
    } else {
        ScriptUse::Program
    }
}

// ---- the dongle behind the gate ----

/// The commands of the app with a dongle as `pw0`.
struct Bench {
    served: Served,
    mock: MockPortwright,
    /// The scripts made so far: each needs a name of its own.
    made: Cell<usize>,
}

impl Bench {
    fn new(mock: MockPortwright) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
        commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        commands.mount("pw0", mock.api()).expect("pw0 is a role");
        Self { served: commands.served(), mock, made: Cell::new(0) }
    }

    /// A new script with `text`, under a name no other one has.
    fn script(&self, text: &str) -> NewScriptOwned {
        self.made.set(self.made.get() + 1);
        NewScriptOwned {
            name: MaxLen::new(format!("example {}", self.made.get())).expect("a name"),
            used_as: use_of(text),
            text: MaxLen::new(text.to_owned()).expect("a text"),
        }
    }

    /// What the check finds in `text`, each with its severity.
    fn findings(&self, text: &str) -> Vec<(Severity, String)> {
        block_on(async {
            let scripts = self.served.scripts();
            let script = scripts.create(&person(), self.script(text)).await.expect("the script is made");
            let report = scripts.check(&person(), script).await.expect("the script is checked");
            let findings = report.findings.iter();
            findings
                .map(|finding| (finding.severity, format!("{:?}: {}", finding.error.at, finding.error.message.as_str())))
                .collect()
        })
    }

    /// Runs `text` to its end: how it ended, and its lines.
    fn run(&self, text: &str) -> (ScriptRunStateOwned, Vec<String>) {
        let scripts = self.served.scripts();
        let run: ScriptRunId = block_on(async {
            let script = scripts.create(&person(), self.script(text)).await.expect("the script is made");
            let CheckReportOwned { revision, list, .. } = scripts.check(&person(), script).await.expect("it is checked");
            let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
            scripts.run(&person(), spec).await.expect("it starts")
        });
        let from = Instant::now();
        let ended = loop {
            let status = block_on(scripts.status(&person(), run)).expect("the run is kept");
            if status.ended.is_some() {
                break status;
            }
            assert!(from.elapsed() < WAIT_MAX, "the run ends in time: {status:?}");
            std::thread::sleep(Duration::from_millis(2));
        };
        let page = block_on(scripts.output(&person(), run, Index::new(0), 100)).expect("the run is kept");
        (ended.state, page.lines.iter().map(|line| line.text.to_string()).collect())
    }

    /// The mode of plug VBUS, as its debug text.
    fn mode(&self) -> String {
        self.mock.look(|state| format!("{:?}", state.plug_vbus_mode))
    }
}

fn person() -> CallContext {
    CallContext::local()
}

#[test]
fn every_example_checks_clean() {
    let bench = Bench::new(MockPortwright::start());
    let files = std::fs::read_dir(domain().join("examples")).expect("the folder is there");
    let mut names: Vec<String> = files
        .map(|file| file.expect("it is listed").path())
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort();
    assert_eq!(names.len(), EXAMPLES, "{names:?}");
    for name in names {
        let text = example(&name);
        let found = bench.findings(&text);
        assert!(found.is_empty(), "{name}: {found:?}");
        let lines = text.lines().count();
        assert!((10..=40).contains(&lines), "{name} has {lines} lines");
        assert!(text.lines().nth(1).is_some_and(|line| line.starts_with("// ")), "{name} says what it does");
    }
}

#[test]
fn every_block_of_the_guide_checks() {
    let guide = read("src/guide.md");
    assert!(guide.lines().count() <= GUIDE_LINES_MAX, "the guide has {} lines", guide.lines().count());
    let bench = Bench::new(MockPortwright::start());
    let blocks: Vec<&str> = guide.split("```rust\n").skip(1).filter_map(|rest| rest.split("```").next()).collect();
    assert!(!blocks.is_empty(), "the guide shows code");
    for block in blocks {
        let is_whole = block.starts_with("// scopewright");
        let found = bench.findings(block);
        // a part of a script does not name its version, which is a warning
        let wrong: Vec<_> = found.iter().filter(|(severity, _)| is_whole || *severity == Severity::Error).collect();
        assert!(wrong.is_empty(), "{wrong:?} in:\n{block}");
    }
}

#[test]
fn the_supply_is_measured_and_goes_off() {
    let bench = Bench::new(MockPortwright::start());
    bench.mock.with(|state| state.reading.current = Ampere::milli(120));
    let (state, lines) = bench.run(&example("supply_measure"));
    assert_eq!(state, ScriptRunStateOwned::Done, "{lines:?}");
    assert_eq!(lines, ["voltage: 5 V", "current: 0.12 A"], "what the meter reads");
    assert_eq!(bench.mode(), "ForceOff", "its on_end switched it off");
}

#[test]
fn the_limits_pass_one_device_and_fail_another() {
    let bench = Bench::new(MockPortwright::start());
    bench.mock.with(|state| state.reading.current = Ampere::milli(120));
    let (state, lines) = bench.run(&example("limits"));
    assert_eq!(state, ScriptRunStateOwned::Done, "both values are within: {lines:?}");
    let passed = [
        "PASS voltage: 5 V, from 4.75 V to 5.25 V",
        "PASS current: 0.12 A, from 50 mA to 0.5 A",
    ];
    assert_eq!(lines, passed, "a line for each value");

    bench.mock.with(|state| state.reading.current = Ampere::milli(700));
    let (state, lines) = bench.run(&example("limits"));
    assert!(matches!(state, ScriptRunStateOwned::Failed { .. }), "too much current: {state:?}");
    assert!(lines[1].starts_with("FAIL current: 0.7 A"), "{lines:?}");
    assert_eq!(bench.mode(), "ForceOff", "also after the failure");
}

#[test]
fn the_scan_waits_for_vio_and_finds_the_sensor() {
    let bench = Bench::new(MockPortwright::start_scene(Scene::I2cSensor));
    bench.mock.with(|state| state.vio_settle_reads = 2);
    let (state, lines) = bench.run(&example("i2c_scan"));
    assert_eq!(state, ScriptRunStateOwned::Done, "{lines:?}");
    assert_eq!(lines, ["0x48", "1 found"], "the sensor of the scene");
    assert!(bench.mock.look(|state| state.vio_mv == 0), "VIO is off again");
}

#[test]
fn a_clean_end_leaves_the_supply_as_it_was() {
    let bench = Bench::new(MockPortwright::start());
    let (state, _) = bench.run(r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.2 V") } };"##);
    assert_eq!(state, ScriptRunStateOwned::Done, "the supply is on before");
    let (state, lines) = bench.run(&example("clean_end"));
    assert_eq!(state, ScriptRunStateOwned::Done, "{lines:?}");
    assert_eq!(lines, ["cycle 1: on", "cycle 2: on", "cycle 3: on", "the supply is as it was"], "in this order");
    let (_, lines) = bench.run("print(pw0.plug.vbus_mode.ForceOn.max_voltage);");
    assert_eq!(lines, ["5.2 V"], "with its own limit");
}

#[test]
fn a_supply_with_a_safe_value_is_off_after_the_run() {
    let bench = Bench::new(MockPortwright::start());
    let (state, lines) = bench.run(&example("safe_supply"));
    assert_eq!(state, ScriptRunStateOwned::Done, "{lines:?}");
    let unguarded = "`pw0` does not guard its outputs itself: should Scopewright or this PC die, they stay as the script left them";
    assert_eq!(lines, [unguarded, "on with a limit of 5.2 V", "on with a limit of 5.5 V"]);
    assert_eq!(bench.mode(), "ForceOff", "the app switched it off");
}

// ---- programs on a host whose answers the test gives ----

/// A host with the commands of the app and of a dongle.
fn host() -> Arc<FakeHost> {
    let mock = MockPortwright::start();
    let model = mock.api().api().expect("the dongle has a model");
    let mut table = fake_table();
    // no request goes out by these ids
    table.add("devices.pw0.", &[0, 0], &model);
    Arc::new(FakeHost::new(table))
}

fn quantity(text: &str) -> Value {
    Value::quantity(parse_quantity(text, None).unwrap_or_else(|error| panic!("{text}: {error}")))
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn map<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Map(fields.map(|(name, value)| (name.to_owned(), value)).into())
}

fn at(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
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

/// The arguments of each call of `path`, given in order.
fn calls_of(host: &FakeHost, path: &str) -> Vec<Vec<Value>> {
    let calls = host.calls().into_iter().filter(|call| call.path == path);
    calls
        .filter_map(|call| match call.op {
            Op::Call(Args::Positional(args)) => Some(args),
            _ => None,
        })
        .collect()
}

/// The time and the value of each quantity appended to `track`.
fn appended(host: &FakeHost, track: &str) -> Vec<(Value, f64)> {
    let calls = calls_of(host, "capture.append").into_iter().filter(|args| args[0] == text(track));
    let items = calls.flat_map(|args| match args.into_iter().nth(1) {
        Some(Value::List(items)) => items,
        other => panic!("a list of items: {other:?}"),
    });
    items
        .map(|item| match field(field(&item, "value"), "Quantity") {
            Value::Quantity(value) => (field(&item, "at").clone(), value.to_f64()),
            other => panic!("a quantity: {other:?}"),
        })
        .collect()
}

/// `values` are `expected` to six digits: a quantity with a fraction may hold an `f32`.
#[track_caller]
fn assert_near(values: impl IntoIterator<Item = f64>, expected: &[f64]) {
    let values: Vec<f64> = values.into_iter().collect();
    let near = |(value, wanted): (&f64, &f64)| (value - wanted).abs() < 1e-6 * wanted.abs().max(1.0);
    let are_near = values.len() == expected.len() && values.iter().zip(expected).all(near);
    assert!(are_near, "{values:?} is not {expected:?}");
}

#[test]
fn the_sweep_plots_a_value_at_each_step() {
    const LEVEL: &str = "devices.pw0.vio.level";
    let host = host();
    host.answer("capture.create_tracks", Ok(Value::List(vec![text("vio"), text("current")])));
    let steps = ["1.8 V", "2.1 V", "2.4 V", "2.7 V", "3 V", "3.3 V"];
    for (index, step) in steps.iter().enumerate() {
        host.answer(LEVEL, Ok(Value::Unit));
        if index == 0 {
            host.answer(LEVEL, Err(HostError::Failed("Busy".to_owned())));
        }
        host.answer(LEVEL, Ok(quantity(step)));
        host.answer("devices.pw0.meter.reading", Ok(map([("current", quantity(&format!("{} mA", 10 * (index + 1))))])));
    }
    crate::run(&example("sweep_plot"), &host).expect("it runs");
    assert_near(appended(&host, "vio").into_iter().map(|(_, value)| value), &[1.8, 2.1, 2.4, 2.7, 3.0, 3.3]);
    assert_near(
        appended(&host, "current").into_iter().map(|(_, value)| value),
        &[0.01, 0.02, 0.03, 0.04, 0.05, 0.06],
    );
    assert_eq!(host.lines().first().map(String::as_str), Some("1.8 V: 10 mA"), "a line for each step");
    let last = host.calls().pop().expect("it made calls");
    assert_eq!((last.path.as_str(), last.op), (LEVEL, Op::Write(quantity("0 V"))), "VIO goes off at the end");
}

#[test]
fn the_power_over_the_supply_becomes_a_table_with_a_plot() {
    const LEVEL: &str = "devices.pw0.vio.level";
    let host = host();
    for (index, step) in ["1.8 V", "2.1 V", "2.4 V", "2.7 V", "3 V", "3.3 V"].iter().enumerate() {
        host.answer(LEVEL, Ok(Value::Unit));
        host.answer(LEVEL, Ok(quantity(step)));
        host.answer("devices.pw0.meter.reading", Ok(map([("current", quantity(&format!("{} mA", 10 * (index + 1))))])));
    }
    crate::run(&example("efficiency"), &host).expect("it runs");
    let named = |path: &str| -> Vec<Value> {
        let calls = host.calls().into_iter().filter(|call| call.path == path);
        calls
            .filter_map(|call| match call.op {
                Op::Call(Args::Named(args)) => Some(Value::Map(args)),
                _ => None,
            })
            .collect()
    };
    let cell = |row: &Value, column: usize| -> f64 {
        let Value::List(rows) = field(field(row, "cells"), "Rows") else {
            panic!("rows: {row:?}")
        };
        let Value::List(cells) = field(&rows[0], "cells") else {
            panic!("cells: {rows:?}")
        };
        match field(&cells[column], "Number") {
            Value::Float(number) => *number,
            other => panic!("a number: {other:?}"),
        }
    };
    let rows = named("data.append");
    assert_near(rows.iter().map(|row| cell(row, 0)), &[1.8, 2.1, 2.4, 2.7, 3.0, 3.3]);
    assert_near(rows.iter().map(|row| cell(row, 2)), &[18.0, 42.0, 72.0, 108.0, 150.0, 198.0]);
    assert_eq!((named("data.finish").len(), named("data.plot").len()), (1, 1));
    assert_eq!(host.lines(), ["6 rows in data/supply-power"]);
    let last = host.calls().pop().expect("it made calls");
    assert_eq!((last.path.as_str(), last.op), (LEVEL, Op::Write(quantity("0 V"))), "VIO goes off at the end");
}

/// A page of the tracks of a UART, each with whether it still records.
fn uart_tracks(tracks: &[(&str, bool)], next: Value) -> Result<Value, HostError> {
    let tracks = tracks.iter().map(|(track, open)| map([("track", text(track)), ("open", Value::Flag(*open))]));
    Ok(map([("tracks", Value::List(tracks.collect())), ("next", next)]))
}

#[test]
fn an_error_on_the_uart_saves_the_second_before_it() {
    let host = host();
    host.answer("capture.tracks", uart_tracks(&[("old", false), ("rx", true)], text("more")));
    host.answer("capture.tracks", uart_tracks(&[("older", false)], Value::Unit));
    let timed_out = map([("TimedOut", map([("until", Value::Time(at(60_000)))]))]);
    host.answer("capture.wait_item", Ok(timed_out));
    let item = map([("at", Value::Time(at(70_000))), ("line", text("ERROR no link"))]);
    host.answer("capture.wait_item", Ok(map([("Item", item)])));
    crate::run(&example("uart_error"), &host).expect("it runs");

    let waits = calls_of(&host, "capture.wait_item");
    assert_eq!(field(&waits[0][0], "tracks"), &Value::List(vec![text("rx")]), "the track that still records");
    let after: Vec<_> = waits.iter().map(|args| field(&args[0], "after").clone()).collect();
    assert_eq!(
        after,
        [Value::Time(at(0)), Value::Time(at(60_000))],
        "the second wait goes on where the first stopped"
    );
    let saved = calls_of(&host, "capture.save_span");
    let range = field(&saved[0][0], "range");
    let span = (field(range, "start"), field(range, "end"));
    assert_eq!(span, (&Value::Time(at(69_000)), &Value::Time(at(70_001))), "the second before, and the error");
    assert_eq!(host.lines(), ["saved the second before: ERROR no link"], "it says so");
}

#[test]
fn an_ended_recording_ends_the_wait_with_an_error() {
    let host = host();
    host.answer("capture.tracks", uart_tracks(&[("rx", true)], Value::Unit));
    host.answer("capture.wait_item", Ok(text("Ended")));
    let fault = crate::run(&example("uart_error"), &host).expect_err("no error came");
    assert_eq!(fault.message, "the recording ended without an error");
}

#[test]
fn vio_goes_off_after_a_scan_though_the_bus_does_not() {
    const LEVEL: &str = "devices.pw0.vio.level";
    const CONFIGURE: &str = "devices.pw0.i2c[0].i2c_configure";
    let host = host();
    host.answer(LEVEL, Ok(Value::Unit));
    host.answer(LEVEL, Ok(quantity("3.3 V")));
    host.answer(CONFIGURE, Ok(Value::Unit));
    host.answer(CONFIGURE, Err(HostError::Failed("Unplugged".to_owned())));
    host.answer("devices.pw0.i2c[0].i2c_scan", Ok(Value::List(vec![map([("Seven", Value::Integer(0x48))])])));
    // whether a failure of its end counts as one of the script is not asked here
    drop(crate::run(&example("i2c_scan"), &host));
    assert_eq!(host.lines(), ["0x48", "1 found"]);
    let off = |call: &sw_script::Call| call.path == LEVEL && call.op == Op::Write(quantity("0 V"));
    assert!(host.calls().iter().any(off), "{:?}", host.calls());
}

#[test]
fn a_supply_that_does_not_come_up_is_told() {
    let host = host();
    for _ in 0..100 {
        host.answer("devices.pw0.meter.vbus_plug", Ok(quantity("0 V")));
    }
    let fault = crate::run(&example("limits"), &host).expect_err("there is no supply");
    assert_eq!(fault.message, "the supply did not come up within 2 s");
    let measured = host.calls().iter().any(|call| call.path == "devices.pw0.meter.reading");
    assert!(!measured && host.lines().is_empty(), "nothing is measured");
}

#[test]
fn the_register_is_read_each_100_ms_into_a_track() {
    let host = host();
    host.answer("capture.create_tracks", Ok(Value::List(vec![text("temperature")])));
    for reading in 0..100 {
        // 23.0625 degrees, and one step below zero at the end
        let data = if reading == 99 { vec![0xFF, 0xF0] } else { vec![0x17, 0x10] };
        host.answer("devices.pw0.i2c[0].i2c_read", Ok(map([("data", Value::Bytes(data))])));
    }
    crate::run(&example("register_track"), &host).expect("it runs");
    let made = appended(&host, "temperature");
    assert_eq!(made.len(), 100, "one value for each reading");
    assert_eq!((&made[0].0, &made[99].0), (&Value::Time(at(0)), &Value::Time(at(9_900))), "100 ms apart");
    assert_near([made[0].1, made[99].1], &[296.2125, 273.0875]);
    let told = host.progress_said().expect("it tells its progress");
    assert_eq!((told.done.get(), told.of.get()), (100, 100), "all of it");
}

#[test]
fn two_tracks_open_as_one_xy_view() {
    let host = host();
    let info = |name: &str, kind: &str, track: i64| {
        let track = map([("run", text("run")), ("track", Value::Integer(track))]);
        map([("name", text(name)), ("kind", text(kind)), ("track", track)])
    };
    let page = |tracks: Vec<Value>, next: Value| Ok(map([("tracks", Value::List(tracks)), ("next", next)]));
    host.answer("capture.tracks", page(vec![info("VIO", "State", 1), info("VIO", "Series", 2)], text("more")));
    host.answer("capture.tracks", page(vec![info("VIO of old", "Series", 3)], Value::Unit));
    host.answer("capture.tracks", page(vec![info("current", "Series", 4)], Value::Unit));
    crate::run(&example("two_tracks"), &host).expect("it runs");
    let opened = calls_of(&host, "layouts.open_widget");
    assert_eq!(opened[0][0], text("xy-view"), "the kind of the XY view");
    let pair = field(&opened[0][1], "Pair");
    let track = |side: &str| field(field(pair, side), "track").clone();
    assert_eq!(
        (track("x"), track("y")),
        (Value::Integer(2), Value::Integer(4)),
        "the series with exactly that name"
    );
    assert_eq!(calls_of(&host, "capture.tracks")[1][1], text("more"), "it reads the second page");
}

#[test]
fn a_retry_waits_longer_each_time_and_gives_up() {
    const READ: &str = "devices.pw0.i2c[0].i2c_read";
    let nack = || Err(HostError::Failed("Nack".to_owned()));
    let answering = host();
    for _ in 0..3 {
        answering.answer(READ, nack());
    }
    answering.answer(READ, Ok(map([("data", Value::Bytes(vec![1]))])));
    crate::run(&example("retry"), &answering).expect("the chip answers");
    assert_eq!(answering.lines(), ["answered at attempt 4"]);
    assert_eq!(sw_script::Host::now(&*answering), at(10 + 20 + 40), "the pauses double");

    let silent = host();
    for _ in 0..100 {
        silent.answer(READ, nack());
    }
    let fault = crate::run(&example("retry"), &silent).expect_err("nobody answers");
    assert!(fault.message.starts_with("no answer after") && fault.message.contains("Nack"), "{fault:?}");
    assert!(sw_script::Host::now(&*silent).raw() <= at(5_000).raw(), "within 5 s");
}

#[test]
fn a_day_is_logged_with_its_progress() {
    let host = host();
    for minute in 0..24 * 60 {
        let current = quantity(&format!("{} mA", 100 + minute % 60));
        host.answer("devices.pw0.meter.reading", Ok(map([("current", current)])));
    }
    crate::run(&example("day_log"), &host).expect("it runs");
    let lines = host.lines();
    assert_eq!(lines.len(), 24, "a line each hour");
    assert_eq!(lines[23], "hour 24: 0.1 A to 0.159 A");
    assert_eq!(sw_script::Host::now(&*host), at(24 * 3_600_000), "a day went by");
    let told = host.progress_said().expect("it tells its progress");
    assert_eq!((told.done.get(), told.of.get()), (1440, 1440), "all of it");
}
