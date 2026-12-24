//! The commands this build does not implement (AI-39): the marks `list` and `describe` carry are those of the commands
//! that refuse.

use crate::Bench;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::time::Duration;
use sw_api::ScopewrightByPath;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::ErrorKind;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, ArgumentOwned, ValueOwned};

/// How long one command may take: some wait for a window this bench has not.
const ANSWER_MAX: Duration = Duration::from_secs(120);

/// The least value `schema` takes, with `defs` for its references.
fn least(schema: &Value, defs: &Value) -> Value {
    if let Some(name) = schema["$ref"].as_str() {
        return least(&defs[name.trim_start_matches("#/$defs/")], defs);
    }
    if let Some(value) = schema.get("const") {
        return value.clone();
    }
    if let Some(any) = schema["oneOf"].as_array().or_else(|| schema["anyOf"].as_array()) {
        // Bytes are a hex string or a list: the list says how many.
        let bytes = any.iter().find(|form| form.get("minItems").is_some());
        return least(bytes.unwrap_or(&any[0]), defs);
    }
    match schema["type"].as_str() {
        Some("null") => Value::Null,
        Some("boolean") => json!(false),
        Some("integer") => json!(schema["minimum"].as_i64().unwrap_or_default().max(0)),
        Some("number") => json!(0),
        Some("string") => json!(schema["x-unit"].as_str().map(|unit| format!("0 {unit}")).unwrap_or_default()),
        Some("array") => {
            let fixed = schema["prefixItems"].as_array().map(|items| items.iter().map(|item| least(item, defs)).collect());
            let count = schema["minItems"].as_u64().unwrap_or_default();
            fixed.unwrap_or_else(|| (0..count).map(|_| least(&schema["items"], defs)).collect())
        }
        _ => {
            let needed = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
            Value::Object(
                needed
                    .map(|name| (name.to_owned(), least(&schema["properties"][name], defs)))
                    .collect::<Map<_, _>>(),
            )
        }
    }
}

/// The bytes of the least arguments `args` take.
fn least_args(args: &[ArgumentOwned], model: &ApiBundleOwned, path: &str) -> Vec<u8> {
    let codec = ww_json::Codec::new(model);
    let schema = codec.args_schema(args).expect("a schema");
    let json = least(&schema, &schema["$defs"]);
    let values = codec.args_from_json(&json, args).unwrap_or_else(|error| panic!("{path} takes {json}: {error}"));
    ValueOwned::ser_args_dyn(&values, args, model).expect("the arguments of the model")
}

/// The call of `item`, or `None` for an area.
fn call_of(item: &ApiItemOwned, model: &ApiBundleOwned, path: &str) -> Option<PathOp> {
    match &item.kind {
        ApiItemKindOwned::Method { args, .. } => Some(PathOp::Call(least_args(args, model, path))),
        ApiItemKindOwned::StreamFn { args, .. } => Some(PathOp::Open(least_args(args, model, path))),
        ApiItemKindOwned::Property { .. } => Some(PathOp::Read),
        ApiItemKindOwned::Stream { .. } => Some(PathOp::Open(Vec::new())),
        _ => None,
    }
}

/// Each command under `level` with its ids and its call.
fn calls(model: &ApiBundleOwned, level: &ApiLevelOwned, at: (&str, &[u32]), out: &mut Vec<(String, Vec<u32>, PathOp)>) {
    for item in &level.items {
        let path = format!("{}{}", at.0, item.ident);
        let ids = [at.1, &[item.id.0]].concat();
        if let Some(op) = call_of(item, model, &path) {
            out.push((path, ids, op));
        } else if matches!(item.kind, ApiItemKindOwned::Trait { .. }) && !item.is_array() {
            let inner = item.get_as_level(model).expect("the app's own areas");
            calls(model, inner, (&format!("{path}."), &ids), out);
        }
    }
}

/// The paths `list` marks.
async fn marked(bench: &Bench) -> BTreeSet<String> {
    let page = bench.ok("list", json!({})).await;
    assert_eq!(page["next"], Value::Null, "one page");
    let entries = page["commands"].as_array().expect("a list").iter();
    let marked = entries.filter(|entry| entry.get("not_built").is_some());
    marked.map(|entry| entry["path"].as_str().expect("a path").to_owned()).collect()
}

#[tokio::test(start_paused = true)]
async fn the_marked_commands_are_those_that_refuse() {
    let bench = Bench::new().await;
    let model = sw_commands::api();
    let mut all = Vec::new();
    calls(&model, &model.root, ("", &[]), &mut all);
    assert!(all.len() > 100, "every area is walked: {}", all.len());
    let marked = marked(&bench).await;
    let root = ScopewrightByPath::new(bench.commands.clone().served()).with_api(model.clone());
    let mut refusing = BTreeSet::new();
    for (path, ids, op) in all {
        // As the person: nothing waits for an approval.
        let answer = tokio::time::timeout(ANSWER_MAX, root.request(&CallContext::local(), &ids, op)).await;
        if let Ok(Err(error)) = answer
            && error.kind() == ErrorKind::Unimplemented
        {
            refusing.insert(path);
        }
    }
    assert_eq!(marked, refusing, "a command that answers `unimplemented` is refused with `refused_unbuilt!`");
}

#[tokio::test(start_paused = true)]
async fn a_command_not_built_says_so_first_and_what_works_today() {
    let bench = Bench::new().await;
    let page = bench.ok("list", json!({})).await;
    let entries = page["commands"].as_array().expect("a list");
    let marked = marked(&bench).await;
    assert!(!marked.is_empty(), "drop this test with the last mark");
    for path in &marked {
        let described = bench.ok("describe", json!({ "path": path })).await;
        let (first, told) = described.as_object().expect("an object").iter().next().expect("not empty");
        assert_eq!(first, "not_built", "{described}");
        let told = told.as_str().expect("a text");
        // The commands it names are there and built.
        for named in told.split('`').skip(1).step_by(2).filter(|named| named.contains('.')) {
            assert!(entries.iter().any(|entry| entry["path"] == named), "{path} names `{named}`");
            assert!(!marked.contains(named), "{path} names `{named}`, not built either");
        }
    }
}
