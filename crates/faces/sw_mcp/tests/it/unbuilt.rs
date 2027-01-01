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

/// The commands built in part: they work, but refuse the least arguments this test gives. Each with what refuses.
const BUILT_IN_PART: [(&str, &str); 0] = [];

/// The least number of `unit` that `schema` takes, 0 where it tells no range. A count, such as the number of an item from 1 on,
/// tells its range in words alone.
fn least_of(schema: &Value, unit: &str) -> String {
    let said = schema["description"].as_str().filter(|_| schema["x-quantity"] == "count");
    let range = said.and_then(|said| said.split_once("(from ")?.1.split_once(" to "));
    format!("{} {unit}", range.map_or("0", |(least, _)| least))
}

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
        Some("string") => json!(schema["x-unit"].as_str().map(|unit| least_of(schema, unit)).unwrap_or_default()),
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

/// The paths `list` marks, over all its pages.
async fn marked(bench: &Bench) -> BTreeSet<String> {
    let mut marked = BTreeSet::new();
    let mut after = Value::Null;
    loop {
        let args = if after.is_null() { json!({}) } else { json!({ "after": after }) };
        let page = bench.ok("list", args).await;
        let entries = page["commands"].as_array().expect("a list").iter();
        let on_page = entries.filter(|entry| entry.get("not_built").is_some());
        marked.extend(on_page.map(|entry| entry["path"].as_str().expect("a path").to_owned()));
        after = page["next"].clone();
        if after.is_null() {
            return marked;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_marked_commands_are_those_that_refuse() {
    let bench = Bench::new().await;
    let model = sw_commands::api();
    let mut all = Vec::new();
    calls(&model, &model.root, ("", &[]), &mut all);
    assert!(all.len() > 100, "every area is walked: {}", all.len());
    // Last: with the least arguments they take every right away.
    all.sort_by_key(|(path, ..)| path.starts_with("actors."));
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
    let in_part: BTreeSet<_> = BUILT_IN_PART.iter().map(|(path, _)| (*path).to_owned()).collect();
    assert!(marked.is_disjoint(&in_part), "a marked command is not built in part: {marked:?}");
    let expected: BTreeSet<_> = marked.union(&in_part).cloned().collect();
    assert_eq!(
        expected, refusing,
        "a command that answers `unimplemented` is refused with `refused_unbuilt!`, or is in `BUILT_IN_PART` as long as it refuses"
    );
}
