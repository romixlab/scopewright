//! A command called as the session's actor: its JSON arguments to the bytes of a request by path, the answer's bytes
//! back to JSON. The request goes to the served root, so the gate rules on every call.

use crate::catalogue::{self, LookupError, Named, Target};
use crate::{FaceError, Root};
use serde_json::{Map, Value, json};
use sw_settings::{McpSettings, ReplySize};
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, Effects, TypeOwned, ValueOwned};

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
        if object.keys().any(|key| !["path", "args", "value"].contains(&key.as_str())) {
            return Err(FaceError::Request("a call takes only `path`, `args` and `value`"));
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
    /// Nothing: a write, or a method without a return value.
    Done,
    /// An array's valid indices.
    Indices,
}

/// Calls `request` through `tool` as `cx`'s actor and answers its result as JSON, at most `reply_max` of it.
pub(crate) async fn call(
    root: &Root,
    cx: &CallContext,
    tool: Tool,
    request: &Request<'_>,
    reply_max: ReplySize,
) -> Result<Value, FaceError> {
    let target = catalogue::resolve(root, cx, request.path).await?;
    let plan = plan(&target, request)?;
    if tool == Tool::Query && !reads_only(plan.effects) {
        let effects = plan.effects.names().collect::<Vec<_>>().join(", ");
        return Err(FaceError::NotRead { path: target.path, effects, instead: "call it with `execute`" });
    }
    let answer = root.request(cx, &target.ids, plan.op).await.map_err(FaceError::Call)?;
    let encoded = answer.into_bytes().map_err(FaceError::Call)?;
    let json = plan.answer.read(&target.model, &encoded)?;
    let size = size_of(&json);
    if size > reply_max {
        return Err(FaceError::TooBig { size, max: reply_max });
    }
    Ok(json)
}

/// Calls each of `calls` in order as `cx`'s actor, stopping at the first error. `cx_of` gives each call its own
/// context: a fresh trace.
pub(crate) async fn batch(
    root: &Root,
    args: &Map<String, Value>,
    limits: &McpSettings,
    mut cx_of: impl FnMut() -> CallContext,
) -> Result<Value, FaceError> {
    let calls = args.get("calls").and_then(Value::as_array).ok_or(FaceError::Request("`calls` is a list"))?;
    if calls.is_empty() || calls.len() > limits.batch_max.get() {
        return Err(FaceError::Batch { max: limits.batch_max });
    }
    let mut results = Vec::with_capacity(calls.len());
    let mut size = ReplySize::new(0);
    for (at, call_json) in calls.iter().enumerate() {
        let object = call_json.as_object().ok_or(FaceError::Request("each call is an object"))?;
        let outcome = match Request::of(object) {
            Ok(request) => self::call(root, &cx_of(), Tool::Execute, &request, limits.reply_max).await,
            Err(error) => Err(error),
        };
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                let failed = json!({ "at": at, "error": error.to_string() });
                return Ok(json!({ "results": results, "failed": failed }));
            }
        };
        size = size + size_of(&result);
        if size > limits.reply_max {
            return Err(FaceError::TooBig { size, max: limits.reply_max });
        }
        results.push(result);
    }
    Ok(json!({ "results": results }))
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
        ApiItemKindOwned::Method { args, return_ty, .. } => {
            let empty = Value::Object(Map::new());
            let model = &target.model;
            let values = codec(model).args_from_json(request.args.unwrap_or(&empty), args).map_err(FaceError::Json)?;
            let encoded = ValueOwned::ser_args_dyn(&values, args, model).map_err(|error| FaceError::Model(error.into()))?;
            let answer = return_ty.clone().map_or(Answer::Done, Answer::Value);
            Ok(Plan {
                op: PathOp::Call(encoded),
                effects: catalogue::item_effects(item),
                answer,
            })
        }
        ApiItemKindOwned::Property { .. } if request.args.is_some() => not("a property: give `value` to write it, nothing to read it"),
        ApiItemKindOwned::Property { ty, .. } => property(&target.model, item, ty, request.value),
        ApiItemKindOwned::Stream { is_up: false, .. } | ApiItemKindOwned::FlowSink { .. } => not("a sink: write to it with `send`"),
        _ => not("a stream: read it with `follow`"),
    }
}

/// A read of the property `item`, or a write of `value` to it.
fn property(model: &ApiBundleOwned, item: &ApiItemOwned, ty: &TypeOwned, value: Option<&Value>) -> Result<Plan, FaceError> {
    let Some(value) = value else {
        return Ok(Plan {
            op: PathOp::Read,
            effects: Effects::READ,
            answer: Answer::Value(ty.clone()),
        });
    };
    let value = codec(model).from_json(value, ty).map_err(FaceError::Json)?;
    let encoded = value.ser_shrink_wrap_dyn(ty, model).map_err(|error| FaceError::Model(error.into()))?;
    Ok(Plan {
        op: PathOp::Write(encoded),
        effects: catalogue::item_effects(item),
        answer: Answer::Done,
    })
}

/// The codec of the face: quantities with their units, as `"2 s"`.
pub(crate) fn codec(model: &ApiBundleOwned) -> ww_json::Codec<'_> {
    ww_json::Codec::new(model).scaled()
}

impl Answer {
    /// The answer's `encoded` bytes as JSON.
    fn read(self, model: &ApiBundleOwned, encoded: &[u8]) -> Result<Value, FaceError> {
        match self {
            Self::Value(ty) => {
                let value = ValueOwned::des_shrink_wrap_dyn(encoded, &ty, model).map_err(|error| FaceError::Model(error.into()))?;
                codec(model).to_json(&value, &ty).map_err(FaceError::Json)
            }
            Self::Done => Ok(Value::Null),
            Self::Indices => {
                let indices = ValidIndicesOwned::from_ww_bytes_owned(encoded).map_err(|error| FaceError::Model(Box::new(error)))?;
                let mut all = indices.iter();
                let listed: Vec<u32> = all.by_ref().take(INDICES_MAX).collect();
                Ok(json!({ "indices": listed, "more": all.next().is_some() }))
            }
        }
    }
}

/// The size of `json` as text.
pub(crate) fn size_of(json: &Value) -> ReplySize {
    ReplySize::new(u64::try_from(json.to_string().len()).expect("a length fits in u64"))
}
