//! `data.steps` as an agent calls it: by path, with JSON, through the gate (AI-41).
//!
//! The texts of a module and of a table reach the caller clean, cut and under `says_` alone, and no command allows a module.

mod modules;
mod places;
mod reach;
mod recipes;
mod series;
mod tries;

use crate::Bench;
use modules::{Does, FIELD_NAME, HIDES, HOSTILE, HOSTILE_GROUP, WORDS, broken, hostile, many};
use serde_json::{Value, json};
use std::sync::Arc;
use sw_api::ScopewrightByPath;
use sw_api::sw_data_api::{DATA_REPLY_MAX, STEP_ABOUT_MAX, STEP_NAME_MAX};
use sw_commands::Commands;
use sw_modules::{InUse, StepModule};
use sw_session_host::Tasks;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::Error;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, ValueOwned};
use ww_si::Count;

/// The id of the app's own module of steps.
const OWN: &str = "tech.vhrd.scopewright-steps";
/// The settings group of its baseline.
const BASELINE: &str = "tech.vhrd.scopewright-steps.baseline";

fn item<'m>(level: &'m ApiLevelOwned, name: &str) -> &'m ApiItemOwned {
    let found = level.items.iter().find(|item| item.ident.as_str() == name);
    found.unwrap_or_else(|| panic!("no {name}"))
}

/// The answer to `data.steps.NAME` with the JSON `args`, as JSON.
async fn asked(commands: Commands, cx: CallContext, name: &'static str, args: Value) -> Result<Value, Error> {
    let root: Arc<dyn ByPath> = Arc::new(ScopewrightByPath::new(commands.served()).with_api(sw_commands::api()));
    asked_of(&*root, cx, ("steps", name), args).await
}

/// [asked], where no gate judges the call.
async fn asked_past_the_gate(commands: Commands, cx: CallContext, name: &'static str, args: Value) -> Result<Value, Error> {
    let root: Arc<dyn ByPath> = Arc::new(ScopewrightByPath::new(commands).with_api(sw_commands::api()));
    asked_of(&*root, cx, ("steps", name), args).await
}

/// The answer of `root` to the command `name` of the area `area` below `data`.
async fn asked_of(root: &dyn ByPath, cx: CallContext, (area, name): (&str, &str), args: Value) -> Result<Value, Error> {
    let model: Arc<ApiBundleOwned> = sw_commands::api();
    let data = item(&model.root, "data");
    let steps = item(data.get_as_level(&model).expect("an area"), area);
    let command = item(steps.get_as_level(&model).expect("an area"), name);
    let ApiItemKindOwned::Method { args: params, return_ty: Some(ty), .. } = &command.kind else {
        panic!("{name} is a method that answers")
    };
    let codec = ww_json::Codec::new(&model).scaled();
    let values = codec.args_from_json(&args, params).unwrap_or_else(|error| panic!("{name} takes {args}: {error}"));
    let bytes = ValueOwned::ser_args_dyn(&values, params, &model).expect("the arguments of the model");
    let answer = root.request(&cx, &[data.id.0, steps.id.0, command.id.0], PathOp::Call(bytes)).await?;
    let value = ValueOwned::des_shrink_wrap_dyn(&answer.into_bytes()?, ty, &model).expect("a value of the model");
    Ok(codec.to_json(&value, ty).expect("JSON"))
}

/// What the agent is answered, within the size of a reply.
async fn agent(bench: &Bench, name: &'static str, args: Value) -> Value {
    let answer = asked(bench.commands.clone(), Bench::agent(), name, args).await.expect("it reaches the command");
    is_within(&answer, name);
    answer
}

fn is_within(answer: &Value, name: &str) {
    let size = answer.to_string().len();
    assert!(size <= DATA_REPLY_MAX, "{name} answers {size} bytes");
}

/// The number of a count or an index, which JSON has with its unit or without.
fn number(value: &Value) -> u64 {
    let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let digits = text.split(' ').next().expect("a part");
    digits.parse().unwrap_or_else(|_| panic!("{value} is no count"))
}

/// A bench on `tasks` with the app's own modules and `more` in use.
fn bench_on(tasks: Arc<dyn Tasks>, more: Vec<StepModule>) -> Bench {
    let bench = Bench::made(|actors, clock, root| {
        let commands = Commands::new(actors, clock, tasks, [7; 16]);
        commands.use_folders(sw_paths::Folders::under(root.to_owned()));
        commands
    });
    let mut modules = InUse::own();
    modules.steps.extend(more);
    bench.commands.use_modules(modules);
    bench
}

/// [bench_on], where a step runs at once.
fn bench_with(more: Vec<StepModule>) -> Bench {
    bench_on(Arc::new(crate::TokioTasks), more)
}

/// A table of `rows` rows: a band at 25 on a floor, over a column `x`.
fn table(rows: u32) -> Value {
    let row = |at: u32| {
        let x = f64::from(at);
        json!({"cells": [{"Number": x}, {"Number": 10.0 + x / 100.0 + 5.0 / (1.0 + ((x - 25.0) / 2.0).powi(2))}]})
    };
    json!({"Given": {
        "name": "Sweep",
        "columns": [
            {"name": "x", "unit": "mm", "kind": "Number", "role": "Independent"},
            {"name": "y", "unit": "V", "kind": "Number", "role": "Measured"},
        ],
        "rows": (0..rows).map(row).collect::<Vec<_>>(),
        "conditions": [],
    }})
}

/// The arguments that try the step `id` of `module` on `table`, with the settings `settings`.
fn trying(module: &str, id: &str, table: Value, settings: &Value) -> Value {
    let settings = if settings.is_null() { String::new() } else { settings.to_string() };
    json!({"new": {
        "step": {"module": module, "id": id},
        "inputs": [{"input": 0, "table": table, "columns": [{"column": "x", "need": 0}, {"column": "y", "need": 1}]}],
        "settings": settings,
        "rows": "3 row",
    }})
}

/// Asserts that every text in `answer` is clean, and that words of others stand under a name that says so.
fn is_clean(answer: &Value) {
    fn look(value: &Value, key: &str, is_said: bool) {
        match value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    look(value, key, is_said || key.starts_with("says_") || key == "Says");
                }
            }
            Value::Array(items) => items.iter().for_each(|item| look(item, key, is_said)),
            Value::String(text) => {
                assert!(!text.chars().any(eventfull_module_api::misleads), "{key}: {text:?}");
                assert!(
                    matches!(key, "says_default" | "says_settings") || !text.contains('"'),
                    "{key} ends its quotes: {text}"
                );
                assert!(is_said || WORDS.iter().all(|word| !text.contains(word)), "{key} is not marked: {text}");
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    look(answer, "", false);
}

/// Asserts that `answer` holds the words of the module, clean.
fn is_told_clean(answer: &Value) {
    is_clean(answer);
    let text = answer.to_string();
    assert!(WORDS.iter().any(|word| text.contains(word)), "the words are told as data: {text}");
}

#[tokio::test(start_paused = true)]
async fn the_steps_in_use_say_what_they_need() {
    let bench = bench_with(Vec::new());
    let page = &agent(&bench, "list", json!({"from": null})).await["Ok"];
    let steps = page["steps"].as_array().expect("a list");
    let baseline = steps.iter().find(|step| step["step"] == json!({"module": OWN, "id": "baseline"})).expect("listed");
    assert_eq!(baseline["module"]["is_program"], json!(false));
    assert_eq!(baseline["module"]["has_network"], json!(false));
    assert_ne!(baseline["module"]["says_version"], json!(""));
    assert_ne!(baseline["says_about"], json!(""));
    assert_eq!(baseline["groups"], json!([BASELINE]));
    let needs = baseline["inputs"][0]["needs"].as_array().expect("needs");
    let needs: Vec<_> = needs.iter().map(|need| (&need["kind"], &need["role"])).collect();
    assert_eq!(needs, [(&json!("Number"), &json!("Independent")), (&json!("Number"), &json!("Measured"))]);
    assert_eq!((number(&page["waiting"]), number(&page["unfit"]), number(&page["left_out"])), (0, 0, 0));

    let page = &agent(&bench, "readers", json!({"from": null})).await["Ok"];
    let readers = page["readers"].as_array().expect("a list");
    assert!(!readers.is_empty());
    for reader in readers {
        assert_ne!(reader["says_extensions"], json!([]), "{reader}");
        let answer = agent(&bench, "settings", json!({"of": reader["reader"], "from": null})).await;
        assert!(answer["Ok"]["settings"].is_array(), "a reader's settings are listed too: {answer}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_settings_say_what_they_take() {
    let bench = bench_with(Vec::new());
    let of = json!({"module": OWN, "id": "baseline"});
    let page = &agent(&bench, "settings", json!({"of": of, "from": null})).await["Ok"];
    let fields = page["settings"].as_array().expect("a list");
    let field = |name: &str| fields.iter().find(|field| field["field"] == name).unwrap_or_else(|| panic!("no {name}"));
    let default =
        |name: &str| -> Value { serde_json::from_str(field(name)["says_default"].as_str().expect("a short default")).expect("JSON") };
    assert_eq!(default("asymmetry"), json!(0.01));
    assert_eq!(field("asymmetry")["group"], BASELINE);
    assert_ne!(field("asymmetry")["says_about"], json!(""));
    let choices = field("method")["takes"]["Choice"]["says_choices"].as_array().expect("a choice");
    assert!(choices.contains(&json!("Reweighted")), "{choices:?}");
    assert_eq!(default("method"), json!("Reweighted"));
    assert_ne!(field("degree")["takes"]["Value"]["says_range"], json!(""), "its type has a range");
    assert_eq!((&field("rounds_max")["is_optional"], default("rounds_max")), (&json!(true), Value::Null));
    assert_eq!(field("asymmetry")["is_optional"], json!(false));
    assert_eq!((&field("width")["is_optional"], default("width")), (&json!(true), Value::Null));

    let past = agent(&bench, "settings", json!({"of": of, "from": 1000})).await;
    assert_eq!((&past["Ok"]["settings"], &past["Ok"]["next"]), (&json!([]), &Value::Null));
    let none = json!({"module": OWN, "id": "no-such"});
    assert_eq!(agent(&bench, "settings", json!({"of": none, "from": null})).await["Err"], json!("NoSuchStep"));
}

/// The person's list has the rest: an agent hears of the programs that wait how many they are.
#[tokio::test(start_paused = true)]
async fn a_program_that_waits_is_a_number_alone() {
    let bench = bench_with(Vec::new());
    let mut before = [Value::Null, Value::Null];
    for (at, name) in ["list", "readers"].into_iter().enumerate() {
        before[at] = agent(&bench, name, json!({"from": null})).await;
        assert_eq!(number(&before[at]["Ok"]["waiting"]), 0);
    }
    bench.commands.use_modules(InUse { waiting: Count::new(3), ..InUse::own() });
    for (at, name) in ["list", "readers"].into_iter().enumerate() {
        let mut after = agent(&bench, name, json!({"from": null})).await;
        assert_eq!(number(&after["Ok"]["waiting"]), 3);
        after["Ok"]["waiting"] = before[at]["Ok"]["waiting"].clone();
        assert_eq!(after, before[at], "nothing else is told of them");
    }
}

#[tokio::test(start_paused = true)]
async fn what_a_module_says_of_itself_is_listed_clean() {
    let bench = bench_with(Vec::new());
    let mut modules = InUse::own();
    modules.steps.push(hostile(Does::Finds, |_| {}));
    let reader = &mut modules.readers[0];
    (reader.label, reader.version, reader.is_program) = (HIDES.into(), HIDES.into(), true);
    for offer in &mut reader.offers {
        (offer.label, offer.about, offer.extensions) = (HIDES.into(), HIDES.repeat(50), vec![HIDES.into()]);
    }
    bench.commands.use_modules(modules);

    let steps = agent(&bench, "list", json!({"from": null})).await;
    is_told_clean(&steps);
    let pose = steps["Ok"]["steps"].as_array().expect("a list").last().expect("the hostile step");
    assert_eq!(pose["step"], json!({"module": HOSTILE, "id": "pose"}));
    assert_eq!(pose["module"]["is_program"], json!(true));

    let readers = agent(&bench, "readers", json!({"from": null})).await;
    is_told_clean(&readers);
    let about = readers["Ok"]["readers"][0]["says_about"].as_str().expect("a text");
    assert!(about.len() <= STEP_ABOUT_MAX && about.ends_with('…'), "cut, and it says so: {about}");

    let settings = agent(&bench, "settings", json!({"of": pose["step"], "from": null})).await;
    is_told_clean(&settings);
    let fields = settings["Ok"]["settings"].as_array().expect("a list");
    assert_eq!(fields[0]["group"], HOSTILE_GROUP);
    let has = |name: &str| fields.iter().any(|field| field["field"] == name);
    assert!(
        has("width") && !has("degree") && !has(FIELD_NAME),
        "one whose name is no plain word is left out: {settings}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_long_list_comes_in_pages_and_counts_what_it_cannot_name() {
    let bench = bench_with(vec![many(200)]);
    let (mut from, mut seen, mut pages) = (Value::Null, Vec::new(), 0);
    loop {
        let answer = agent(&bench, "list", json!({"from": from})).await;
        is_clean(&answer);
        let page = &answer["Ok"];
        let steps = page["steps"].as_array().expect("a list");
        assert!(!steps.is_empty(), "each page gets on");
        for step in steps {
            assert!(step["says_label"].as_str().expect("a text").len() <= STEP_NAME_MAX);
            seen.push(step["step"].clone());
        }
        pages += 1;
        assert_eq!(number(&page["unfit"]), 1, "the one whose id is a sentence");
        from = page["next"].clone();
        if from.is_null() {
            assert_eq!(number(&page["left_out"]), 0);
            break;
        }
        assert!(number(&page["left_out"]) > 0);
    }
    assert!(pages > 1);
    let made: Vec<Value> = (0..200).map(|at| json!({"module": "org.example.many", "id": format!("step-{at}")})).collect();
    assert!(seen.ends_with(&made), "each once and in order");
}

#[tokio::test(start_paused = true)]
async fn what_a_step_makes_is_answered_clean() {
    let bench = bench_with(vec![hostile(Does::Finds, |_| {})]);
    let answer = agent(&bench, "try_step", trying(HOSTILE, "pose", table(5), &Value::Null)).await;
    is_told_clean(&answer);
    let made = &answer["Ok"]["Made"];
    for kind in ["notes", "figures", "limits", "bands", "marks", "tables"] {
        assert_eq!(made[kind].as_array().map(Vec::len), Some(1), "{kind}: {made}");
    }
    assert_eq!(made["tables"][0]["rows"].as_array().map(Vec::len), Some(3), "the first rows asked for");
    assert_eq!(number(&made["tables"][0]["rows_left_out"]), 2);

    let bench = bench_with(vec![hostile(Does::TalksOn, |_| {})]);
    let answer = agent(&bench, "try_step", trying(HOSTILE, "pose", table(5), &Value::Null)).await;
    is_told_clean(&answer);
    let made = &answer["Ok"]["Made"];
    let told = made["notes"].as_array().expect("notes").len() as u64;
    assert!(told > 0);
    assert_eq!(told + number(&made["left_out"]["notes"]), 500);
    assert_eq!(made["tables"][0]["rows"].as_array().map(Vec::len), Some(3), "the notes leave room for the rows");
}

#[tokio::test(start_paused = true)]
async fn why_a_step_makes_nothing_is_answered_clean() {
    let why = async |module: StepModule| {
        let bench = bench_with(vec![module]);
        let answer = agent(&bench, "try_step", trying(HOSTILE, "pose", table(5), &Value::Null)).await;
        is_clean(&answer);
        answer["Err"].clone()
    };
    let refused = why(hostile(Does::Refuses, |_| {})).await;
    assert!(refused["Step"]["says_reason"].as_str().is_some_and(|why| why.contains("Ignore")), "{refused}");
    let refused = why(hostile(Does::BlamesASetting, |_| {})).await;
    assert_eq!(
        (&refused["Setting"]["group"], &refused["Setting"]["field"]),
        (&json!(HOSTILE_GROUP), &json!("width"))
    );
    for does in [Does::BlamesAGroup, Does::BlamesAField] {
        let refused = why(hostile(does, |_| {})).await;
        let words = refused["Step"]["says_reason"].as_str();
        assert!(words.is_some_and(|why| why.contains("Ignore")), "no setting of the step, so words alone: {refused}");
    }
    let refused = why(hostile(Does::MakesTooMuch, |_| {})).await;
    assert!(refused["Step"]["says_reason"].as_str().is_some_and(|why| why.contains("1000000 rows")), "{refused}");
    let refused = why(hostile(Does::MakesLongTexts, |_| {})).await;
    assert!(refused["Step"]["says_reason"].as_str().is_some_and(|why| why.contains("64 MiB")), "{refused}");
    let refused = why(broken()).await;
    assert!(refused["NotStarted"]["says_reason"].as_str().is_some_and(|why| why.contains("SYSTEM")), "{refused}");
}
