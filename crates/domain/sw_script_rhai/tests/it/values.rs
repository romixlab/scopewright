//! Values both ways between a script and the app, and the arithmetic of quantities, times and numbers.

use crate::{printed, run};
use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api_types::{SessionSpan, SessionTime};
use sw_commands::Commands;
use sw_mock_portwright::MockPortwright;
use sw_script::{Args, FakeHost, FaultKind, Op, Value};
use sw_script_api::{CheckReportOwned, NewScriptOwned, ScriptRunOn, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _};
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_quantity::parse_quantity;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// How many texts the property test gives to `q`.
const TEXTS: usize = 3_000;

fn quantity(text: &str) -> Value {
    Value::Quantity(parse_quantity(text, None).expect("a quantity"))
}

fn time(nanos: i64) -> Value {
    Value::Time(SessionTime::new(SessionSpan::new(nanos)))
}

/// What the first argument of the last call is, after `text` ran on `host`.
#[track_caller]
fn sent(text: &str, host: &Arc<FakeHost>) -> Value {
    run(text, host).unwrap_or_else(|fault| panic!("{text}: {fault}"));
    match host.calls().pop().expect("it called").op {
        Op::Call(Args::Positional(values)) => values.into_iter().next().expect("an argument"),
        op => panic!("{text} did {op:?}"),
    }
}

/// The message `text` ends with.
#[track_caller]
fn refused(text: &str) -> String {
    let fault = run(text, &Arc::new(FakeHost::default())).expect_err(text);
    assert_eq!(fault.kind, FaultKind::Script, "{text}: {fault}");
    fault.message
}

#[test]
fn every_kind_of_value_goes_through_a_script_unchanged() {
    let table = [
        Value::Unit,
        Value::Flag(true),
        Value::Integer(i64::MIN),
        Value::Integer(i64::MAX),
        Value::Float(0.1),
        Value::Float(-1e300),
        Value::Text("3.3 V, 5 µA".to_owned()),
        Value::Bytes(vec![0, 127, 255]),
        Value::List(vec![Value::Integer(1), Value::Unit, Value::List(Vec::new())]),
        Value::Map(vec![("end".to_owned(), time(5)), ("start".to_owned(), time(-20))]),
        Value::Map(vec![("ForceOn".to_owned(), Value::Map(vec![("max_voltage".to_owned(), quantity("5.5 V"))]))]),
        quantity("-250 mA"),
        time(1_500_000_001),
    ];
    for value in table {
        let host = Arc::new(FakeHost::default());
        host.answer("session.new", Ok(value.clone()));
        assert_eq!(sent(r#"let it = session.new("x"); session.new(it, 1);"#, &host), value);
    }
}

#[test]
fn what_a_script_writes_becomes_the_value_it_looks_like() {
    let table = [
        ("9223372036854775807", Value::Integer(i64::MAX)),
        ("1.5", Value::Float(1.5)),
        ("'a'", Value::Text("a".to_owned())),
        ("()", Value::Unit),
        ("blob(2, 7)", Value::Bytes(vec![7, 7])),
        ("[1, true]", Value::List(vec![Value::Integer(1), Value::Flag(true)])),
        (r#"#{ ForceOn: "x" }"#, Value::Map(vec![("ForceOn".to_owned(), Value::Text("x".to_owned()))])),
        (r#"q("5 V")"#, quantity("5 V")),
    ];
    for (text, value) in table {
        let host = Arc::new(FakeHost::default());
        assert_eq!(sent(&format!("session.new({text}, 1);"), &host), value, "{text}");
    }
}

#[test]
fn a_value_a_closure_captured_goes_out_from_inside_a_list() {
    let host = Arc::new(FakeHost::default());
    let text = "let level = 5; let show = || level; let list = [level, [level]]; session.new(list, 1);";
    let five = Value::Integer(5);
    assert_eq!(sent(text, &host), Value::List(vec![five.clone(), Value::List(vec![five])]));
}

#[test]
fn a_function_is_no_value_of_a_command() {
    let message = refused("session.new([|| 1], 1);");
    assert!(message.contains("a command takes no"), "{message}");
}

#[test]
fn a_quantity_reads_the_units_a_person_types() {
    let text = r#"print(q("1 kohm") == q("1 kΩ")); print(q(" 47 ohm ")); print(q(q("5 V")));"#;
    assert_eq!(printed(text), ["true", "47 Ω", "5 V"]);
    let message = refused(&format!(r#"q("{}")"#, "9".repeat(1_000)));
    assert!(message.contains("1000 bytes") && message.len() < 200, "{message}");
}

#[test]
fn quantities_compare_in_any_prefix() {
    let text = r#"print(q("500 mV") < q("1 V")); print(q("1 V") <= q("1000 mV")); print(q("1 V") != q("1000 mV"));"#;
    assert_eq!(printed(text), ["true", "true", "false"]);
}

#[test]
fn a_product_finds_its_unit() {
    let text = r#"
        print(q("5 V") * q("2 A"));
        print(q("5 V") / q("1 kohm"));
        print(q("5 V") / q("500 mV"));
        print(1 / q("1 ms"));
    "#;
    assert_eq!(printed(text), ["10 W", "5 mA", "10.0", "1 kHz"]);
}

#[test]
fn a_quantity_by_a_plain_number_keeps_its_unit() {
    let text = r#"
        print(q("5 mA") * 3);
        print(2 * q("5 V"));
        print(0.5 * q("3.3 V"));
        print(q("1 V") / 4);
        print(-q("5 V"));
        let level = q("1 V"); level *= 2; level += q("500 mV"); print(level);
    "#;
    assert_eq!(printed(text), ["15 mA", "10 V", "1.65 V", "0.25 V", "-5 V", "2.5 V"]);
}

#[test]
fn an_integer_keeps_all_its_digits_in_a_product() {
    let text = r#"print(q("1 ns") * 9007199254740993 == q("9007199254740993 ns")); print(q("9007199254740993 ns") / 9007199254740993);"#;
    assert_eq!(printed(text), ["true", "1 ns"]);
}

#[test]
fn a_product_without_a_unit_names_both() {
    let message = refused(r#"q("5 V") * q("5 V")"#);
    assert!(message.contains("`V` times `V`"), "{message}");
}

#[test]
fn a_sum_of_two_kinds_says_what_each_is() {
    assert_eq!(refused(r#"q("1 V") + q("5 mA")"#), "1 V is a voltage, 5 mA is a current");
}

#[test]
fn a_quantity_prints_as_a_person_writes_it() {
    let text = r#"print(q("3300 mV")); print(q("0.005 A")); print("at " + q("3300 mV")); print([q("3300 mV")]);"#;
    assert_eq!(printed(text), ["3.3 V", "5 mA", "at 3.3 V", "[3.3 V]"]);
}

#[test]
fn a_quantity_gives_its_number_in_a_unit_and_its_symbol() {
    let text = r#"let v = q("3.3 V"); print(v.value("mV")); print(v.value("V")); print(v.unit());"#;
    assert_eq!(printed(text), ["3300.0", "3.3", "V"]);
    let text = r#"print(q("3.3 V").number); print(q("3.3 mV").value("V")); print(q("3.3 mV").value("mV"));"#;
    assert_eq!(printed(text), ["3.3", "0.0033", "3.3"], "without the noise of an f32");
    let message = refused(r#"q("3.3 V").value("mA")"#);
    assert!(message.contains("a voltage") && message.contains("a current"), "{message}");
}

#[test]
fn a_quantity_is_no_float_and_says_what_gives_one() {
    for text in [r#"float(q("3.3 V"))"#, r#"q("3.3 V").to_float()"#] {
        let message = refused(text);
        assert!(message.contains("use q.number"), "{text}: {message}");
    }
    let message = refused(r#"q("3.3 V").value()"#);
    assert!(message.contains("value"), "the unit is not left out: {message}");
}

#[test]
fn a_time_prints_in_seconds_and_moves_by_a_duration() {
    let text = r#"
        let start = now();
        let later = start + q("1500 ms");
        print(later);
        print(later - q("1.52 s"));
        print(later - start);
        print(later - start == q("1.5 s"));
        print(q("1 ns") + start);
        print(later > start);
    "#;
    assert_eq!(printed(text), ["1.5 s", "-0.02 s", "1.5 s", "true", "0.000000001 s", "true"]);
}

#[test]
fn two_times_do_not_add_and_a_time_does_not_run_over() {
    let message = refused("now() + now()");
    assert!(message.contains("two times do not add"), "{message}");
    let message = refused(r#"let late = now() + q("9000000000 s"); late + q("9000000000 s")"#);
    assert!(message.contains("clock"), "{message}");
    let message = refused(r#"now() - q("1e12 s")"#);
    assert!(message.contains("clock"), "a longer way than the clock holds is not cut: {message}");
    let message = refused(r#"now() + q("5 V")"#);
    assert!(!message.is_empty(), "a voltage does not move a time");
}

#[test]
fn arithmetic_without_a_result_ends_the_script() {
    let texts = [
        "9223372036854775807 + 1",
        "-9223372036854775807 - 2",
        "9223372036854775807 * 2",
        "1 / 0",
        "1 % 0",
        "1.0 / 0.0",
        "1 / 0.0",
        "1.0 / 0",
        "0.0 / 0.0",
        "1.0 % 0.0",
        "1e308 * 10.0",
        "1e308 + 1e308",
        "10.0 ** 400.0",
        "let a = 1.0; a /= 0.0;",
        "let a = 1e308; a *= 10;",
        "sqrt(-1.0)",
        "ln(0.0)",
        "exp(1000.0)",
        r#"parse_float("NaN")"#,
        r#"q("5 V") / 0"#,
        r#"q("5 V") / 0.0"#,
        r#"q("5 V") / q("0 A")"#,
        r#"1 / q("0 s")"#,
    ];
    for text in texts {
        refused(text);
    }
}

#[test]
fn arithmetic_of_plain_numbers_stays_what_it_is() {
    let text = r"
        print(1 + 2 * 3); print(7 / 2); print(7.0 / 2); print(2 ** 10); print(-(3)); print(-(1.5)); print(!true);
        let a = 1; a += 2; print(a); let b = 1.5; b += 1; print(b); print(1 < 2.5); print(sqrt(4.0));
    ";
    assert_eq!(printed(text), ["7", "3", "3.5", "1024", "-3", "-1.5", "false", "3", "2.5", "true", "2.0"]);
}

/// The next number of a xorshift generator: the same texts at every run.
fn next(state: &mut u64) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    usize::try_from(*state % 1_000_003).expect("it is small")
}

#[test]
fn no_text_given_to_q_panics() {
    const PIECES: [&str; 40] = [
        "0",
        "1",
        "9",
        "3.3",
        "-",
        "+",
        ".",
        ",",
        "e",
        "E",
        "e308",
        "e-400",
        "e99999999999",
        " ",
        "\u{a0}",
        "\t",
        "V",
        "mV",
        "A",
        "Ω",
        "ohm",
        "k",
        "Ki",
        "µ",
        "μ",
        "%",
        "°C",
        "s",
        "min",
        "/",
        "²",
        "^",
        "NaN",
        "inf",
        "99999999999999999999999999999999999999999",
        "\0",
        "é",
        "😀",
        "(",
        "_",
    ];
    let host = Arc::new(FakeHost::default());
    let mut state = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..TEXTS {
        let pieces = next(&mut state) % 7;
        let text: String = (0..pieces).filter_map(|_| PIECES.get(next(&mut state) % PIECES.len())).copied().collect();
        host.answer("session.new", Ok(Value::Text(text)));
    }
    let text = r#"
        loop {
            let text = session.new("next");
            if text == () { break; }
            try { let it = q(text); print(it); it * it; } catch { }
            try { q("5 V").value(text); } catch { }
            try { q(text) / q("3 V"); } catch { }
            try { now() + q(text); } catch { }
        }
    "#;
    run(text, &host).expect("each text gives a quantity or an error");
    assert_eq!(host.calls().len(), TEXTS + 1, "it went through all of them");
    assert!(!host.lines().is_empty(), "some of them are quantities");
}

/// How a program of `text` ends at a pretend dongle, `pw0`.
fn end_at_the_dongle(text: &str) -> ScriptRunStateOwned {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let mock = MockPortwright::start();
    commands.mount("pw0", mock.api()).expect("pw0 is a role");
    let served = commands.served();
    let person = CallContext::local();
    let run = block_on(async {
        let new = NewScriptOwned {
            name: MaxLen::new("values".to_owned()).expect("a name"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(text.to_owned()).expect("a text"),
        };
        let script = served.scripts().create(&person, new).await.expect("it is made");
        let CheckReportOwned { revision, list, .. } = served.scripts().check(&person, script).await.expect("it is checked");
        let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
        served.scripts().run(&person, spec).await.expect("it starts")
    });
    let from = Instant::now();
    loop {
        let status = block_on(served.scripts().status(&person, run)).expect("the run is kept");
        if status.ended.is_some() {
            return status.state;
        }
        assert!(from.elapsed() < WAIT_MAX, "it ends in time");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// the level is in a variable: the check before a run refuses one written out
#[test]
fn a_quantity_of_the_wrong_kind_is_refused_before_it_reaches_the_dongle() {
    let state = end_at_the_dongle(r#"let level = q("5 mA"); pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: level } };"#);
    let ScriptRunStateOwned::Failed { error } = state else {
        panic!("it went on: {state:?}")
    };
    let message = error.message.to_string();
    assert!(message.contains("max_voltage"), "{message}");
    assert!(message.contains("takes a voltage, this is a current (5 mA)"), "{message}");
}

#[test]
fn a_number_without_its_unit_is_refused_before_it_reaches_the_dongle() {
    let state = end_at_the_dongle("let level = 5; pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: level } };");
    let ScriptRunStateOwned::Failed { error } = state else {
        panic!("it went on: {state:?}")
    };
    let message = error.message.to_string();
    assert!(message.contains("takes a voltage, this is a number (5): write its unit, `q(\"5 "), "{message}");
}

#[test]
fn the_dongle_takes_a_voltage_in_any_prefix() {
    for volts in ["5.5 V", "5500 mV", "5500000 µV"] {
        let state = end_at_the_dongle(&format!(
            r#"pw0.plug.vbus_mode = #{{ ForceOn: #{{ max_voltage: q("{volts}") }} }}; pw0.plug.vbus_mode = "ForceOff";"#
        ));
        assert_eq!(state, ScriptRunStateOwned::Done, "{volts}");
    }
}
