//! The messages of a script's process: each survives the way there and back, and none takes more memory than it may.

use eventfull_show_api::{ShownBatchOwned, ShownItemOwned, SummaryOwned};
use sw_items::script::{ScriptItemOwned, Verdict};
use sw_link::script::*;
use sw_script_api::{RunProgress, TextPlace};
use ww_api::prelude::*;
use ww_si::exact_units::Magnitude;
use ww_si::ww_numeric::{NumericBaseType, NumericValue};
use ww_si::{Count, Nanos, Prefix, SIExprOwned, units};

/// A text or a list that is within its bound.
macro_rules! short {
    ($value:expr) => {
        MaxLen::new($value).expect("it is short")
    };
}

fn number() -> NumberOwned {
    NumberOwned {
        scale: ScaleOwned::Prefix(Prefix::Milli),
        value: NumericValue::I128(-3_300),
        unit: UnitOwned::Known(SIExprOwned::from(<units::Volt as ww_si::Unit>::EXPR)),
        storage: Some(Stored {
            base: NumericBaseType::I32,
            min: Some(End::Integer(i128::MIN)),
            max: Some(End::Float(1.5)),
            is_nan_allowed: false,
            is_finite: true,
        }),
        origin: None,
    }
}

/// `{ "a": [(), true, -5, 1.5, 0x0102, -3300 mV, 7 ns] }`, and a number of an odd scale and unit.
fn value() -> FlatOwned {
    let odd = NumberOwned {
        scale: ScaleOwned::Exact { symbol: String::new(), magnitude: Magnitude::ONE },
        unit: UnitOwned::Named("Furlong".to_owned()),
        storage: None,
        ..number()
    };
    let nodes = vec![
        NodeOwned::Map { count: Count::new(1) },
        NodeOwned::Text("a".to_owned()),
        NodeOwned::List { count: Count::new(8) },
        NodeOwned::Unit,
        NodeOwned::Flag(true),
        NodeOwned::Integer(-5),
        NodeOwned::Float(1.5),
        NodeOwned::Bytes(vec![1, 2]),
        NodeOwned::Quantity(Box::new(number())),
        NodeOwned::Quantity(Box::new(odd)),
        NodeOwned::Time(Nanos::new(7)),
    ];
    FlatOwned { nodes: short!(nodes) }
}

fn names() -> NamesOwned {
    let name = NameOwned {
        path: short!("devices.pw0.uart[*].send".to_owned()),
        kind: NameKind::Method,
        args: short!(vec!["data".to_owned(), "at".to_owned()]),
    };
    NamesOwned { names: short!(vec![name]) }
}

fn limits() -> ScriptLimits {
    ScriptLimits {
        steps_max: Count::new(20_000_000_000),
        calls_max: Count::new(32),
        text_max: Count::new(1_000_000),
        list_max: Count::new(100_000),
        map_max: Count::new(10_000),
        variables_max: Count::new(256),
        functions_max: Count::new(256),
        nesting_max: Count::new(48),
        memory_max: Count::new(256_000_000),
    }
}

fn within() -> Within {
    Within { from: Nanos::new(-1), to: Nanos::new(i64::MAX) }
}

fn start(purpose: PurposeOwned) -> ToScriptOwned {
    ToScriptOwned::Start {
        contract: VERSION,
        text: short!("sleep(q(\"1 s\"));".to_owned()),
        limits: limits(),
        purpose,
    }
}

#[test]
fn all_the_app_says_arrives_as_it_was_said() {
    let answers = [
        AnswerOwned::Value { value: value() },
        AnswerOwned::Opened { stream: 3 },
        AnswerOwned::Item { item: None },
        AnswerOwned::Ended,
        AnswerOwned::Item { item: Some(value()) },
        AnswerOwned::Time { now: Nanos::new(5) },
        AnswerOwned::Slept,
        AnswerOwned::Names { names: None },
        AnswerOwned::Names { names: Some(names()) },
        AnswerOwned::Span { span: Some(within()) },
        AnswerOwned::Summary {
            summary: Some(Summary {
                min: -1.0,
                max: 2.0,
                mean: 0.5,
                count: Count::new(10_000_000),
                deviation: Some(0.1),
            }),
        },
        AnswerOwned::Crossings {
            crossings: short!(vec![Crossing { at: Nanos::new(1), is_rising: true }]),
        },
        AnswerOwned::Stopped,
        AnswerOwned::Failed { why: short!("refused".to_owned()) },
    ];
    let mut all = vec![
        start(PurposeOwned::Program { names: names() }),
        start(PurposeOwned::Settings),
        start(PurposeOwned::Analysis { settings: value(), unit: short!("V".to_owned()) }),
        start(PurposeOwned::Decoder { name: short!("nmea".to_owned()), params: short!(vec![1]) }),
        start(PurposeOwned::Look),
        ToScriptOwned::Show { items: value() },
        ToScriptOwned::Sum { first: value(), count: Count::new(9_000) },
        ToScriptOwned::Stop,
        ToScriptOwned::Over,
        ToScriptOwned::Hold { is_held: true },
        ToScriptOwned::Feed { batch: short!(vec![super::item(1, b"a")]) },
        ToScriptOwned::Finish,
    ];
    all.extend(answers.map(|answer| ToScriptOwned::Answer { answer }));
    for said in all {
        let bytes = said.to_ww_bytes_owned().expect("it serializes");
        assert_eq!(ToScriptOwned::from_ww_bytes_owned(&bytes).expect("it reads"), said);
    }
}

fn bad() -> BadScriptOwned {
    BadScriptOwned {
        kind: Badness::Limit,
        at: None,
        why: short!("too many steps".to_owned()),
    }
}

fn stepped(fault: Option<BadScriptOwned>) -> FromScriptOwned {
    let step = sw_link::StepOwned { puts: short!(Vec::new()), refused: Count::new(1) };
    FromScriptOwned::Stepped { step, left: Count::new(3), fault }
}

#[test]
fn all_a_script_says_arrives_as_it_was_said() {
    let at = Some(TextPlace { line: 4, column: 2 });
    let path = || short!("devices.pw0.led".to_owned());
    let call = |op| AskOwned::Call { path: path(), op };
    let asks = [
        call(OpOwned::Read),
        call(OpOwned::Write { value: value() }),
        call(OpOwned::Send { items: value() }),
        call(OpOwned::Call { args: ArgumentsOwned::None }),
        AskOwned::Open {
            path: path(),
            args: ArgumentsOwned::Positional { values: value() },
        },
        AskOwned::Open { path: path(), args: ArgumentsOwned::Named { values: value() } },
        AskOwned::Next { stream: 3, until: Some(Nanos::new(9)) },
        AskOwned::Now,
        AskOwned::SleepUntil { until: Nanos::new(9) },
        AskOwned::Names,
        AskOwned::Span,
        AskOwned::Summary { within: within() },
        AskOwned::Crossings { within: within(), level: 1.65, most: Count::new(9) },
    ];
    let item = ScriptItemOwned {
        title: short!("GPGGA".to_owned()),
        verdict: Verdict::Ok,
        values: short!(Vec::new()),
        bytes: short!(vec![1, 2, 3]),
    };
    let track = |holds| FromScriptOwned::Track { name: short!("rms".to_owned()), holds };
    let mut all = vec![
        FromScriptOwned::Ready,
        FromScriptOwned::Refused { reason: short!("no".to_owned()) },
        FromScriptOwned::Steps { steps: Count::new(64) },
        FromScriptOwned::Print { text: short!("hello".to_owned()) },
        FromScriptOwned::Progress { progress: RunProgress { done: Count::new(1), of: Count::new(2) } },
        FromScriptOwned::Close { stream: 3 },
        FromScriptOwned::Ending,
        FromScriptOwned::Settings { settings: value() },
        track(HoldsOwned::Series { unit: short!("V".to_owned()) }),
        track(HoldsOwned::Items),
        FromScriptOwned::Points { points: short!(vec![Point { at: Nanos::new(1), value: 0.5 }; 3]) },
        FromScriptOwned::Spreads {
            spreads: short!(vec![SpreadPoint { at: Nanos::new(1), mean: 0.5, deviation: 0.1 }; 3]),
        },
        FromScriptOwned::Items { items: short!(vec![MadeItemOwned { within: within(), item }]) },
        FromScriptOwned::Look {
            said: LookSaidOwned::Items {
                shown: ShownBatchOwned { items: vec![ShownItemOwned::of("GPGGA")] },
            },
        },
        FromScriptOwned::Look {
            said: LookSaidOwned::Summary { summary: SummaryOwned::default() },
        },
        stepped(None),
        stepped(Some(bad())),
        FromScriptOwned::Ended { fault: None },
        FromScriptOwned::Ended { fault: Some(BadScriptOwned { at, ..bad() }) },
    ];
    all.extend(asks.map(|ask| FromScriptOwned::Ask { at, steps: Count::new(128), ask }));
    for said in all {
        let bytes = said.to_ww_bytes_owned().expect("it serializes");
        assert_eq!(FromScriptOwned::from_ww_bytes_owned(&bytes).expect("it reads"), said);
        // a process that dies while it writes leaves a part: that is an error or another message, never a panic
        for end in 0..bytes.len() {
            drop(FromScriptOwned::from_ww_bytes_owned(&bytes[..end]));
        }
    }
}

#[test]
fn a_value_of_more_nodes_than_it_may_have_is_no_message() {
    assert!(MaxLen::<_, NODES_MAX>::new(vec![NodeOwned::Unit; NODES_MAX + 1]).is_err(), "nor made");
    // a node takes this many bytes of the reader's memory, and as little as half a byte of the message
    assert!(size_of::<NodeOwned>() <= 32, "{} bytes", size_of::<NodeOwned>());
}

#[test]
fn a_million_points_take_a_few_messages() {
    let points = vec![Point { at: Nanos::new(i64::MAX), value: f64::MAX }; POINTS_MAX];
    let bytes = FromScriptOwned::Points { points: short!(points) }.to_ww_bytes_owned().expect("it serializes");
    assert!(bytes.len() < 2 * 1_024 * 1_024, "{} bytes", bytes.len());
}

/// The seeds of the fuzz target `script_message`, each also cut short and with each byte changed.
#[test]
fn the_corpus_of_script_message_panics_nothing() {
    let seeds = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/script_message");
    let mut count = 0;
    for seed in std::fs::read_dir(seeds).expect("the seeds are in git") {
        let bytes = std::fs::read(seed.expect("a file").path()).expect("it reads");
        super::fuzzed::read(&bytes);
        for at in 0..bytes.len() {
            super::fuzzed::read(&bytes[..at]);
            for with in [0x00, 0x7f, 0x80, 0xff, bytes[at] ^ 0x10, bytes[at] ^ 0x01] {
                let mut changed = bytes.clone();
                changed[at] = with;
                super::fuzzed::read(&changed);
            }
        }
        count += 1;
    }
    assert!(count > 20, "{count} seeds");
}
