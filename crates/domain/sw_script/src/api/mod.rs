//! The command API as a script reaches it: by path, through the gate, as the script's own actor.

use crate::host::{Args, Call, Op};
use crate::table::{Command, CommandKind, Found, Table};
use crate::value::Value;
use core::fmt;
use serde_json::{Map, Value as Json};
use std::sync::Arc;
use sw_api::Caller;
use wire_weaver::ValidIndicesOwned;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, Written};
use wire_weaver::call::{Error, ItemStream, item_source};
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::stream::Positioned;
use ww_json::JsonError;
use ww_quantity::DynQuantity;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ArgumentOwned, TypeOwned, ValueOwned};

/// The mount array at the root that holds the devices by role.
const DEVICES: &str = "devices";
/// Most valid indices of an array a script gets.
const INDICES_MAX: usize = 4_096;

/// Why a call has no result.
#[derive(Debug)]
pub enum CallFailed {
    /// No command has that path.
    Unknown(String),
    /// The path is used in a way its item does not take.
    NotSo {
        /// The path.
        path: String,
        /// How it is used.
        what: &'static str,
    },
    /// An argument does not fit its type.
    Value(JsonError),
    /// The model and the bytes do not agree.
    Model(String),
    /// The gate refused it, or the callee could not do it.
    Call(Error),
    /// The command answered its own error.
    Answered(String),
}

impl fmt::Display for CallFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(path) => write!(f, "`{path}` names no command"),
            Self::NotSo { path, what } => write!(f, "`{path}` {what}"),
            Self::Value(error) => error.fmt(f),
            Self::Model(why) => write!(f, "the answer cannot be read: {why}"),
            Self::Call(error) => error.fmt(f),
            Self::Answered(error) => f.write_str(error),
        }
    }
}

impl core::error::Error for CallFailed {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Value(error) => Some(error),
            Self::Call(error) => Some(error),
            _ => None,
        }
    }
}

/// The command API behind its gate, as one connection calls it.
#[derive(Clone)]
pub struct Api {
    root: Arc<dyn ByPath>,
    caller: Caller,
}

/// The items of an open stream.
pub struct Items {
    items: Source,
    ty: TypeOwned,
    model: Arc<ApiBundleOwned>,
}

/// How a stream's items come.
enum Source {
    /// Each as its bytes.
    Plain(ItemStream<Vec<u8>>),
    /// Each at its position, with the gaps between.
    Positioned(ItemStream<Positioned<Vec<u8>>>),
}

/// How an answer's bytes read.
enum Answer {
    Value(TypeOwned),
    Done,
    Written(Option<TypeOwned>),
    Indices,
}

impl Api {
    /// `root` by path, and `caller` for the devices it holds, on one connection.
    pub fn new(root: Arc<dyn ByPath>, caller: Caller) -> Self {
        Self { root, caller }
    }

    /// The caller, for what goes not by path.
    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    /// Every command there is now, the devices' among them. A device without a model has none.
    ///
    /// # Errors
    ///
    /// When the gate or a device refuses to say what is there.
    pub async fn table(&self) -> Result<Table, Error> {
        let mut table = Table::default();
        let model = self.root.api().ok_or_else(|| Error::internal("the command API has no model"))?;
        table.add("", &[], &model);
        let Some(devices) = model.root.items.iter().find(|item| item.ident == DEVICES) else {
            return Ok(table);
        };
        let cx = self.caller.cx();
        for index in self.caller.devices_valid_indices(&cx).await?.iter() {
            let role = self.caller.devices_key(&cx, index).await?;
            let slot = self.caller.devices(&cx, index).await?;
            if let Some(model) = slot.api(&cx).await? {
                let ids = [devices.id.0, index, ww_self::mount::API];
                table.add(&format!("{DEVICES}.{}.", role.0.as_str()), &ids, &model);
            }
        }
        Ok(table)
    }

    /// Does `call`, whose path `table` holds.
    ///
    /// # Errors
    ///
    /// Why it has no result.
    pub async fn call(&self, table: &Table, call: &Call) -> Result<Value, CallFailed> {
        let Found { command, ids } = table.find(&call.path).ok_or_else(|| CallFailed::Unknown(call.path.clone()))?;
        let (op, answer) = plan(command, call)?;
        let answered = self.root.request(&self.caller.cx(), &ids, op).await.map_err(CallFailed::Call)?;
        answer.read(&command.model, answered)
    }

    /// Opens the stream at `path`, which `table` holds.
    ///
    /// # Errors
    ///
    /// Why it did not open.
    pub async fn open(&self, table: &Table, path: &str, args: &Args) -> Result<Items, CallFailed> {
        let Found { command, ids } = table.find(path).ok_or_else(|| CallFailed::Unknown(path.to_owned()))?;
        let model = &command.model;
        let Opening { args, ty, return_ty } = opening(command, path, args)?;
        let items = match self.root.request(&self.caller.cx(), &ids, PathOp::Open(args)).await.map_err(CallFailed::Call)? {
            PathAnswer::Stream { items, .. } => Source::Plain(items),
            PathAnswer::Positioned { items, .. } => Source::Positioned(items),
            // a stream function answers bytes when it refused to open
            other => {
                Answer::of(return_ty).read(model, other)?;
                return Err(not_so(path, "did not open"));
            }
        };
        Ok(Items { items, ty, model: model.clone() })
    }
}

impl fmt::Debug for Api {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Api").field("caller", &self.caller).finish_non_exhaustive()
    }
}

impl Items {
    /// The next item; `None` at the end.
    ///
    /// # Errors
    ///
    /// When the stream broke, or an item is not of its type.
    pub async fn next(&mut self) -> Result<Option<Value>, CallFailed> {
        use futures_lite::StreamExt as _;
        let encoded = match &mut self.items {
            Source::Plain(items) => items.next().await.transpose().map_err(CallFailed::Call)?,
            Source::Positioned(items) => loop {
                match items.next().await.transpose().map_err(CallFailed::Call)? {
                    Some(Positioned::Item { value, .. }) => break Some(value),
                    Some(_) => {}
                    None => break None,
                }
            },
        };
        encoded.map(|encoded| value(&self.model, &self.ty, &encoded)).transpose()
    }
}

fn not_so(path: &str, what: &'static str) -> CallFailed {
    CallFailed::NotSo { path: path.to_owned(), what }
}

/// How a stream opens.
struct Opening {
    /// The bytes of its arguments.
    args: Vec<u8>,
    /// The type of its items.
    ty: TypeOwned,
    /// The type of what it answers when it refuses.
    return_ty: Option<TypeOwned>,
}

/// How the stream `command` at `path` opens with `args`.
fn opening(command: &Command, path: &str, args: &Args) -> Result<Opening, CallFailed> {
    let model = &command.model;
    if let ApiItemKindOwned::Stream { ty, is_up: true } = &command.item.kind {
        return match args {
            Args::None => Ok(Opening { args: Vec::new(), ty: ty.clone(), return_ty: None }),
            _ => Err(not_so(path, "takes no arguments")),
        };
    }
    let stream = command.item.kind.as_stream_fn().ok_or_else(|| not_so(path, "is no stream"))?;
    let ty = stream.path_item_ty(model).map_err(|error| CallFailed::Model(error.to_string()))?;
    Ok(Opening {
        args: encoded(model, stream.args, args)?,
        ty,
        return_ty: stream.return_ty.cloned(),
    })
}

/// What `call` sends to `command`, and how its answer reads.
fn plan(command: &Command, call: &Call) -> Result<(PathOp, Answer), CallFailed> {
    let model = &command.model;
    match (&command.item.kind, &call.op) {
        (_, Op::Read) if command.kind == CommandKind::Array => Ok((PathOp::Read, Answer::Indices)),
        (ApiItemKindOwned::Method { args, return_ty, .. }, Op::Call(given)) => {
            Ok((PathOp::Call(encoded(model, args, given)?), Answer::of(return_ty.clone())))
        }
        (ApiItemKindOwned::Property { ty, .. }, Op::Read) => Ok((PathOp::Read, Answer::Value(ty.clone()))),
        (ApiItemKindOwned::Property { ty, write_err_ty, .. }, Op::Write(value)) => {
            Ok((PathOp::Write(item(model, ty, value)?), Answer::Written(write_err_ty.clone())))
        }
        (ApiItemKindOwned::Stream { ty, is_up: false } | ApiItemKindOwned::FlowSink { ty, .. }, Op::Send(items)) => {
            let items = items.iter().map(|value| item(model, ty, value)).collect::<Result<Vec<_>, _>>()?;
            Ok((PathOp::Sink(item_source(futures_lite::stream::iter(items))), Answer::Done))
        }
        (kind, _) => Err(not_so(&call.path, used(kind))),
    }
}

/// What an item of `kind` is, and what a script does with it.
fn used(kind: &ApiItemKindOwned) -> &'static str {
    match kind {
        ApiItemKindOwned::Method { .. } => "is a method: call it",
        ApiItemKindOwned::Property { .. } => "is a property: read it or give it a value",
        ApiItemKindOwned::Stream { is_up: false, .. } | ApiItemKindOwned::FlowSink { .. } => "is a sink: send to it",
        ApiItemKindOwned::Trait { .. } => "is an array: take an element by its index",
        _ => "is a stream: open it",
    }
}

/// The bytes of the arguments `given` for `params`.
fn encoded(model: &ApiBundleOwned, params: &[ArgumentOwned], given: &Args) -> Result<Vec<u8>, CallFailed> {
    let named: Map<String, Json> = match given {
        Args::None => Map::new(),
        Args::Named(values) => values.iter().map(|(name, value)| (name.clone(), value.to_json())).collect(),
        Args::Positional(values) => {
            if values.len() > params.len() {
                return Err(CallFailed::Answered(format!("it takes {} arguments, not {}", params.len(), values.len())));
            }
            params.iter().zip(values).map(|(param, value)| (param.ident.clone(), value.to_json())).collect()
        }
    };
    let values = ww_json::Codec::new(model).args_from_json(&Json::Object(named), params).map_err(CallFailed::Value)?;
    ValueOwned::ser_args_dyn(&values, params, model).map_err(|error| CallFailed::Model(error.to_string()))
}

/// The bytes of `value` as one of type `ty`.
fn item(model: &ApiBundleOwned, ty: &TypeOwned, value: &Value) -> Result<Vec<u8>, CallFailed> {
    let value = ww_json::Codec::new(model).from_json(&value.to_json(), ty).map_err(CallFailed::Value)?;
    value.ser_shrink_wrap_dyn(ty, model).map_err(|error| CallFailed::Model(error.to_string()))
}

impl Answer {
    fn of(return_ty: Option<TypeOwned>) -> Self {
        return_ty.map_or(Self::Done, Self::Value)
    }

    fn read(self, model: &ApiBundleOwned, answer: PathAnswer) -> Result<Value, CallFailed> {
        match self {
            Self::Value(ty) => value(model, &ty, &answer.into_bytes().map_err(CallFailed::Call)?),
            Self::Done => answer.into_bytes().map(|_empty| Value::Unit).map_err(CallFailed::Call),
            Self::Written(error) => match answer.into_written().map_err(CallFailed::Call)? {
                Written::Done => Ok(Value::Unit),
                Written::Refused(encoded) => {
                    let error = error.ok_or_else(|| CallFailed::Model("a write was refused with an unknown error".to_owned()))?;
                    let answered = TypeOwned::Result {
                        ok_ty: Box::new(TypeOwned::Tuple(Vec::new())),
                        err_ty: Box::new(error),
                    };
                    value(model, &answered, &encoded)
                }
            },
            Self::Indices => {
                let encoded = answer.into_bytes().map_err(CallFailed::Call)?;
                let indices = ValidIndicesOwned::from_ww_bytes_owned(&encoded).map_err(|error| CallFailed::Model(format!("{error:?}")))?;
                Ok(Value::List(indices.iter().take(INDICES_MAX).map(|index| Value::Integer(index.into())).collect()))
            }
        }
    }
}

/// The value of type `ty` in `encoded`. A `Result` gives its value; its error is [CallFailed::Answered].
fn value(model: &ApiBundleOwned, ty: &TypeOwned, encoded: &[u8]) -> Result<Value, CallFailed> {
    let value = ValueOwned::des_shrink_wrap_dyn(encoded, ty, model).map_err(|error| CallFailed::Model(error.to_string()))?;
    match (value, ty) {
        (ValueOwned::Result(Ok(value)), TypeOwned::Result { ok_ty, .. }) => read(model, ok_ty, &value),
        (ValueOwned::Result(Err(error)), TypeOwned::Result { err_ty, .. }) => {
            let told = ww_json::Codec::new(model).scaled().to_json(&error, err_ty).map_err(CallFailed::Value)?;
            Err(CallFailed::Answered(match told {
                Json::String(name) => name,
                other => other.to_string(),
            }))
        }
        (value, ty) => read(model, ty, &value),
    }
}

/// `value` of type `ty` as a script sees it: a quantity stays one, the rest goes through JSON.
fn read(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned) -> Result<Value, CallFailed> {
    if let Some(quantity) = DynQuantity::from_value(value, ty, model) {
        return Ok(Value::Quantity(quantity));
    }
    let json = ww_json::Codec::new(model).scaled().to_json(value, ty).map_err(CallFailed::Value)?;
    Ok(Value::from_json(json))
}
