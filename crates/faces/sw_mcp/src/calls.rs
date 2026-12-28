//! A command called as the session's actor: its JSON arguments to the bytes of a request by path, the answer's bytes
//! back to JSON. The request goes to the served root, so the gate rules on every call.

use crate::catalogue::{self, LookupError, Named, Target};
use crate::pictures::{self, Reply};
use crate::projects::{Fixed, PROJECT, Projects};
use crate::{FaceError, Oversized, Root, json_text, refs};
use serde_json::{Map, Value, json};
use sw_settings::{McpSettings, ReplySize};
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp, Written};
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ArgumentOwned, Effects, FieldsOwned, TypeOwned, ValueOwned};

/// Most valid indices of an array in one reply.
const INDICES_MAX: usize = 1024;

/// Whether a command with `effects` only reads: what `query` takes.
pub(crate) fn reads_only(effects: Effects) -> bool {
    effects == Effects::READ
}

/// The tool a call came through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    /// Read commands only.
    Query,
    /// Any command.
    Execute,
}

/// One call as an agent writes it: `{ "path": .., "args": {..} }`, or `"value"` for a write to a property.
pub(crate) struct Request<'a> {
    path: &'a str,
    args: Option<&'a Value>,
    value: Option<&'a Value>,
}

impl<'a> Request<'a> {
    /// The call in `object`, a tool's arguments or an element of a batch.
    pub(crate) fn of(object: &'a Map<String, Value>) -> Result<Self, FaceError> {
        let path = object.get("path").and_then(Value::as_str).ok_or(FaceError::Request("`path` is a string"))?;
        if object.keys().any(|key| !["path", "args", "value", PROJECT].contains(&key.as_str())) {
            return Err(FaceError::Request("a call takes only `path`, `args`, `value` and `project`"));
        }
        Ok(Self { path, args: object.get("args"), value: object.get("value") })
    }
}

/// What a request does at its target, and how its answer reads.
struct Plan {
    op: PathOp,
    effects: Effects,
    answer: Answer,
}

/// How the answer's bytes read.
enum Answer {
    /// A value of this type.
    Value(TypeOwned),
    /// Nothing: a method without a return value.
    Done,
    /// Nothing, or the value was refused with an error of this type; `None` for a property without one.
    Written(Option<TypeOwned>),
    /// An array's valid indices.
    Indices,
}

/// What the paths of recorded data begin with.
const RECORDED: &str = "capture.";

/// Calls `request` through `tool` as `cx`'s actor and answers its result as JSON, at most `reply_max` of it.
pub(crate) async fn call(
    root: &Root,
    cx: &CallContext,
    tool: Tool,
    request: &Request<'_>,
    reply_max: ReplySize,
) -> Result<Reply, FaceError> {
    let target = catalogue::resolve(root, cx, request.path).await?;
    let plan = plan(&target, request)?;
    if tool == Tool::Query && !reads_only(plan.effects) {
        let effects = plan.effects.names().collect::<Vec<_>>().join(", ");
        return Err(FaceError::NotRead { path: target.path, effects, instead: "call it with `execute`" });
    }
    let answer = root.request(cx, &target.ids, plan.op).await.map_err(FaceError::Call)?;
    if let (true, Answer::Value(ty)) = (pictures::is_picture(&target.path), &plan.answer) {
        let encoded = answer.into_bytes().map_err(FaceError::Call)?;
        return Reply::of_picture(&target.model, (ty, &encoded), reply_max);
    }
    let mut reply = plan.answer.read(&target.model, answer)?;
    reply.json = measured(&target.path, reply.json);
    let size = size_of(&reply.json);
    if size > reply_max {
        return Err(FaceError::TooBig { what: Oversized::Reply, size, max: reply_max });
    }
    Ok(reply)
}

/// Calls each of `calls` in order, each for the project it names or that of the batch, stopping at the first that fails:
/// one that did not run, and one that answers an error. `cx_of` gives each call its own context: a fresh trace. The answer
/// names the project of each call beside its result; `failed` holds the place of the one that failed and its error.
pub(crate) async fn batch(
    root: &Root,
    args: &Map<String, Value>,
    limits: &McpSettings,
    projects: &Projects<'_>,
    mut cx_of: impl FnMut() -> CallContext,
) -> Result<Value, FaceError> {
    let calls = args.get("calls").and_then(Value::as_array).ok_or(FaceError::Request("`calls` is a list"))?;
    if calls.is_empty() || calls.len() > limits.batch_max.get() {
        return Err(FaceError::Count { of: "calls", max: limits.batch_max });
    }
    if args.keys().any(|key| !["calls", PROJECT].contains(&key.as_str())) {
        return Err(FaceError::Request("`batch` takes only `calls` and `project`"));
    }
    let mut results = Vec::with_capacity(calls.len());
    let mut went = Vec::with_capacity(calls.len());
    let mut size = ReplySize::new(0);
    for (at, call_json) in calls.iter().enumerate() {
        let object = call_json.as_object().ok_or(FaceError::Request("each call is an object"))?;
        let outcome = match in_batch(object, args, projects, &cx_of()) {
            Ok((request, fixed)) => {
                went.push(fixed.project.map(|project| project.session().0));
                self::call(root, &fixed.cx, Tool::Execute, &request, limits.reply_max).await
            }
            Err(error) => Err(error),
        };
        let result = match outcome {
            Ok(reply) if !reply.is_refusal => reply.json,
            failed => {
                let failed = failed_at(at, failed);
                return Ok(json!({ "results": results, "projects": went, "failed": failed }));
            }
        };
        size = size + size_of(&result);
        if size > limits.reply_max {
            return Err(FaceError::TooBig { what: Oversized::Reply, size, max: limits.reply_max });
        }
        results.push(result);
    }
    Ok(json!({ "results": results, "projects": went }))
}

/// What a batch says of its call `at`, which failed: the error the command answered with what it means, else why the call
/// did not run.
fn failed_at(at: usize, failed: Result<Reply, FaceError>) -> Value {
    let mut told = Map::from_iter([("at".to_owned(), json!(at))]);
    match failed {
        Ok(Reply { json: Value::Object(refusal), .. }) => told.extend(refusal),
        Ok(Reply { json, .. }) => drop(told.insert("Err".to_owned(), json)),
        Err(error) => drop(told.insert("error".to_owned(), Value::String(error.to_string()))),
    }
    Value::Object(told)
}

/// The call `object` of the batch `args`, for the project it names, else the batch, else the caller's default. That one is looked
/// up as the call's turn comes: an attach before it counts.
fn in_batch<'a>(
    object: &'a Map<String, Value>,
    args: &Map<String, Value>,
    projects: &Projects<'_>,
    cx: &CallContext,
) -> Result<(Request<'a>, Fixed), FaceError> {
    let request = Request::of(object)?;
    if pictures::is_picture(request.path) {
        return Err(FaceError::Request("a picture is not taken in a `batch`: use `query` or `execute`"));
    }
    let names_one = object.get(PROJECT).is_some_and(|project| !project.is_null());
    let fixed = projects.fix(cx, if names_one { object } else { args })?;
    Ok((request, fixed))
}

fn plan(target: &Target, request: &Request<'_>) -> Result<Plan, FaceError> {
    let not = |what| Err(LookupError::NotCommand { path: target.path.clone(), what }.into());
    let Named::Item(item) = &target.named else {
        if request.args.is_some() || request.value.is_some() {
            return not("an array: it takes no `args` or `value`");
        }
        return Ok(Plan {
            op: PathOp::Read,
            effects: Effects::READ,
            answer: Answer::Indices,
        });
    };
    match &item.kind {
        ApiItemKindOwned::Method { .. } if request.value.is_some() => not("a method: give `args`, not `value`"),
        ApiItemKindOwned::Method { args, return_ty, .. } => Ok(Plan {
            op: PathOp::Call(encoded_args(&target.model, args, request.args)?),
            effects: catalogue::item_effects(item),
            answer: return_ty.clone().map_or(Answer::Done, Answer::Value),
        }),
        ApiItemKindOwned::Property { .. } if request.args.is_some() => not("a property: give `value` to write it, nothing to read it"),
        ApiItemKindOwned::Property { ty, write_err_ty, .. } => match request.value {
            Some(value) => write(&target.model, item, (ty, write_err_ty.as_ref()), value),
            None => Ok(Plan {
                op: PathOp::Read,
                effects: Effects::READ,
                answer: Answer::Value(ty.clone()),
            }),
        },
        ApiItemKindOwned::Stream { is_up: false, .. } | ApiItemKindOwned::FlowSink { .. } => not("a sink: write to it with `send`"),
        _ => not("a stream: read it with `follow`"),
    }
}

/// The bytes of the arguments `params` of a method or a stream function from the agent's `args`.
pub(crate) fn encoded_args(model: &ApiBundleOwned, params: &[ArgumentOwned], args: Option<&Value>) -> Result<Vec<u8>, FaceError> {
    let empty = Value::Object(Map::new());
    let args = refs::bared(model, params, json_text::closed(model, params, args.unwrap_or(&empty)));
    let values = codec(model).args_from_json(&args, params).map_err(FaceError::Json)?;
    ValueOwned::ser_args_dyn(&values, params, model).map_err(|error| FaceError::Model(error.into()))
}

/// A write of `value` to the property `item` of type `ty`, which refuses one with an `error`.
fn write(
    model: &ApiBundleOwned,
    item: &ApiItemOwned,
    (ty, error): (&TypeOwned, Option<&TypeOwned>),
    value: &Value,
) -> Result<Plan, FaceError> {
    let value = codec(model).from_json(value, ty).map_err(FaceError::Json)?;
    let encoded = value.ser_shrink_wrap_dyn(ty, model).map_err(|error| FaceError::Model(error.into()))?;
    Ok(Plan {
        op: PathOp::Write(encoded),
        effects: catalogue::item_effects(item),
        answer: Answer::Written(error.cloned()),
    })
}

/// The codec of the face: quantities with their units, as `"2 s"`.
pub(crate) fn codec(model: &ApiBundleOwned) -> ww_json::Codec<'_> {
    ww_json::Codec::new(model).scaled()
}

impl Answer {
    /// The device's `answer`.
    fn read(self, model: &ApiBundleOwned, answer: PathAnswer) -> Result<Reply, FaceError> {
        match self {
            Self::Value(ty) => {
                let json = value_json(model, &ty, &answer.into_bytes().map_err(FaceError::Call)?)?;
                let is_refusal = matches!(ty.get_in_line(model), Ok(TypeOwned::Result { .. })) && json.get("Err").is_some();
                let json = told(model, &ty, json);
                Ok(if is_refusal { Reply::of_refusal(json) } else { Reply::of(json) })
            }
            Self::Done => answer.into_bytes().map(|_empty| Reply::of(Value::Null)).map_err(FaceError::Call),
            Self::Written(error) => written(model, error, answer.into_written().map_err(FaceError::Call)?),
            Self::Indices => valid_indices(answer),
        }
    }
}

/// The valid indices of an array in the device's `answer`, at most [INDICES_MAX] of them.
fn valid_indices(answer: PathAnswer) -> Result<Reply, FaceError> {
    let encoded = answer.into_bytes().map_err(FaceError::Call)?;
    let indices = ValidIndicesOwned::from_ww_bytes_owned(&encoded).map_err(|error| FaceError::Model(Box::new(error)))?;
    let mut all = indices.iter();
    let listed: Vec<u32> = all.by_ref().take(INDICES_MAX).collect();
    Ok(Reply::of(json!({ "indices": listed, "more": all.next().is_some() })))
}

/// How a write ended; `error` is the type of the property's error.
fn written(model: &ApiBundleOwned, error: Option<TypeOwned>, ended: Written) -> Result<Reply, FaceError> {
    let Written::Refused(encoded) = ended else {
        return Ok(Reply::of(Value::Null));
    };
    let error = error.ok_or_else(|| FaceError::model("a write was refused with an error its property does not name"))?;
    let answered = TypeOwned::Result {
        ok_ty: Box::new(TypeOwned::Tuple(Vec::new())),
        err_ty: Box::new(error),
    };
    Ok(Reply::of_refusal(told(model, &answered, value_json(model, &answered, &encoded)?)))
}

/// The `encoded` value of type `ty` as JSON. Its numbers are exact: an agent gives a setting back as it read it.
pub(crate) fn value_json(model: &ApiBundleOwned, ty: &TypeOwned, encoded: &[u8]) -> Result<Value, FaceError> {
    let value = ValueOwned::des_shrink_wrap_dyn(encoded, ty, model).map_err(|error| FaceError::Model(error.into()))?;
    let mut json = json_text::opened(model, ty, codec(model).to_json(&value, ty).map_err(FaceError::Json)?)?;
    sw_questions::unwidened(&mut json);
    Ok(json)
}

/// `json`, an answer or an item of `path`: what was recorded has six digits. An agent pays for each, and what needs them all
/// reads the API or an export.
pub(crate) fn measured(path: &str, mut json: Value) -> Value {
    if path.starts_with(RECORDED) {
        sw_questions::rounded(&mut json);
    }
    json
}

/// `answer` of type `ty`; an error beside what its docs say of it, so a reader needs no schema to know what it is.
pub(crate) fn told(model: &ApiBundleOwned, ty: &TypeOwned, mut answer: Value) -> Value {
    if let Ok(TypeOwned::Result { err_ty, .. }) = ty.get_in_line(model)
        && let Some(means) = answer.get("Err").and_then(|error| means(model, err_ty, error))
        && let Value::Object(answer) = &mut answer
    {
        answer.insert("means".to_owned(), Value::String(means));
    }
    answer
}

/// What the docs of `ty` say of its variant `error`, each field they name in braces as its value or as what the docs
/// say of it.
fn means(model: &ApiBundleOwned, ty: &TypeOwned, error: &Value) -> Option<String> {
    let Ok(TypeOwned::Enum(ty)) = ty.get_in_line(model) else {
        return None;
    };
    let (name, held) = match error {
        Value::String(name) => (name, &Value::Null),
        Value::Object(fields) => fields.iter().next()?,
        _ => return None,
    };
    let variant = ty.variants.iter().find(|variant| variant.ident == *name)?;
    let mut text = variant.docs.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ");
    let (FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields)) = &variant.fields else {
        return (!text.is_empty()).then_some(text);
    };
    for (at, field) in fields.iter().enumerate() {
        let name = field.ident.clone().unwrap_or_else(|| at.to_string());
        let value = held.get(&name).unwrap_or(held);
        let told = means(model, &field.ty, value).or_else(|| value.as_str().map(str::to_owned));
        text = text.replace(&format!("{{{name}}}"), &told.unwrap_or_else(|| value.to_string()));
    }
    (!text.is_empty()).then_some(text)
}

/// The size of `json` as text.
pub(crate) fn size_of(json: &Value) -> ReplySize {
    ReplySize::new(u64::try_from(json.to_string().len()).expect("a length fits in u64"))
}
