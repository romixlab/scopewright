//! The command API as a script reaches it: by path, through the gate, as the script's own actor.

mod answer;
mod convert;
mod direct;
mod units;

use self::answer::read;
use self::convert::{encoded, item, sink_item};
use crate::host::{Args, Call, Op};
use crate::table::{Command, CommandKind, Found, Table};
use crate::value::Value;
use core::fmt;
use serde_json::Value as Json;
use std::sync::Arc;
use sw_api::{Caller, DeviceChanged};
use wire_weaver::ValidIndicesOwned;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, Written, item_at};
use wire_weaver::call::{Error, ErrorKind, ItemStream, MessageKind, item_source};
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::slot::TaggedApi;
use wire_weaver::stream::Positioned;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_json::JsonError;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, TypeOwned, ValueOwned};
use ww_si::units::Item;
use ww_si::{Count, Index};

/// The mount array at the root that holds the devices by role.
const DEVICES: &str = "devices";
/// Most valid indices of an array a script gets.
const INDICES_MAX: usize = 4_096;
/// What a call to a slot of a device answers once another API is loaded there, or none (DEV-40).
const IS_GONE: &str = "is of a module that is no longer in its slot of the device: a script started again sees what is there now";
/// What a script does with an array.
const IS_ARRAY: &str = "is an array: take an element by its index";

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
    Argument {
        /// Which, what it takes and what came.
        told: String,
        /// What the codec says.
        cause: JsonError,
    },
    /// An answer has no form a script reads.
    Value(JsonError),
    /// The model and the bytes do not agree.
    Model(String),
    /// The gate refused it, or the callee could not do it.
    Call(Error),
    /// The command answered its own error.
    Answered(String),
    /// The callee answered, so it did the call, and the answer cannot be read.
    Unread(Box<Self>),
}

impl CallFailed {
    /// Whether the callee may have done the call all the same: its answer was lost or cannot be read.
    pub(crate) fn may_have_been_done(&self) -> bool {
        match self {
            Self::Unread(_) => true,
            // the slot refused it before the device saw it
            Self::Call(error) if DeviceChanged::is_in(error) => false,
            Self::Call(error) => match error.kind() {
                ErrorKind::Unavailable | ErrorKind::DeadlineExceeded | ErrorKind::Cancelled | ErrorKind::Internal => true,
                ErrorKind::MessageTooBig(over) => over.message == MessageKind::Reply,
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether the device or its firmware changed since the commands were read: they are read anew before the next call.
    pub(crate) fn is_changed(&self) -> bool {
        matches!(self, Self::Call(error) if DeviceChanged::is_in(error))
    }
}

/// Why a request, or an item of a stream, failed.
fn call_failed(error: Error) -> CallFailed {
    CallFailed::Call(DeviceChanged::told(error))
}

impl fmt::Display for CallFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(path) => write!(f, "`{path}` names no command"),
            Self::NotSo { path, what } => write!(f, "`{path}` {what}"),
            Self::Argument { told, .. } => f.write_str(told),
            Self::Value(error) => error.fmt(f),
            Self::Model(why) => write!(f, "the answer cannot be read: {why}"),
            Self::Call(error) => error.fmt(f),
            Self::Answered(error) => f.write_str(error),
            Self::Unread(why) => why.fmt(f),
        }
    }
}

impl core::error::Error for CallFailed {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Argument { cause: error, .. } | Self::Value(error) => Some(error),
            Self::Call(error) => Some(error),
            Self::Unread(why) => why.source(),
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
    /// `None` once they ended: a stream is not asked again after that.
    items: Option<Source>,
    /// What went missing since the last [Self::take_lost], in the units of the stream.
    lost: u64,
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
            let entry = self.caller.devices_key(&cx, index).await?;
            let name = entry.0.as_str();
            // a slot of a device has its name after the device's role
            let api = if name.contains('.') {
                self.loaded(Index::new(index)).await?.map(|(hash, api)| {
                    table.note_loaded(index, hash);
                    api
                })
            } else {
                self.caller.devices(&cx, index).await?.api_with_tag(&cx).await?
            };
            if let Some(api) = api {
                let ids = [devices.id.0, index, ww_self::mount::API];
                table.add_tagged(&format!("{DEVICES}.{name}."), &ids, &api);
            }
        }
        Ok(table)
    }

    /// The hash and the model of what is loaded in the slot at `index`; `None` for an empty one, and for one read while its
    /// module changes: it has none of the commands of either.
    async fn loaded(&self, index: Index<Item, u32>) -> Result<Option<(Vec<u8>, TaggedApi)>, Error> {
        let cx = self.caller.cx();
        let slot = self.caller.devices(&cx, index.get()).await?;
        let before = hash_of(slot.presence(&cx).await?);
        let api = slot.api_with_tag(&cx).await?;
        let now = hash_of(slot.presence(&cx).await?);
        Ok(before.filter(|before| now.as_ref() == Some(before)).zip(api))
    }

    /// Does `call`, whose path `table` holds.
    ///
    /// # Errors
    ///
    /// Why it has no result.
    pub async fn call(&self, table: &Table, call: &Call) -> Result<Value, CallFailed> {
        let Found { command, ids } = table.find(&call.path).ok_or_else(|| CallFailed::Unknown(call.path.clone()))?;
        let (op, answer) = plan(command, call)?;
        self.is_still_loaded(table, &call.path, &ids).await?;
        let answered = self.root.request(&self.caller.cx(), &ids, command.tagged(op)).await.map_err(call_failed)?;
        answer.read(&command.model, answered).map_err(|error| match error {
            CallFailed::Value(_) | CallFailed::Model(_) => CallFailed::Unread(Box::new(error)),
            error => error,
        })
    }

    /// Refuses the command at `path`, whose ids are `ids`, when it is of a slot of a device that has another API now than the
    /// one `table` was read from: what was meant for one module never goes to the next.
    async fn is_still_loaded(&self, table: &Table, path: &str, ids: &[u32]) -> Result<(), CallFailed> {
        let slot = ids.get(1).copied().filter(|_| path.starts_with(DEVICES));
        let Some((at, before)) = slot.and_then(|at| Some((at, table.loaded(at)?))) else {
            return Ok(());
        };
        let cx = self.caller.cx();
        let slot = self.caller.devices(&cx, at).await.map_err(CallFailed::Call)?;
        let now = hash_of(slot.presence(&cx).await.map_err(CallFailed::Call)?);
        if now.as_deref() == Some(before) {
            Ok(())
        } else {
            Err(not_so(path, IS_GONE))
        }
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
        self.is_still_loaded(table, path, &ids).await?;
        let op = command.tagged(PathOp::Open(args));
        let items = match self.root.request(&self.caller.cx(), &ids, op).await.map_err(call_failed)? {
            PathAnswer::Stream { items, .. } => Source::Plain(items),
            PathAnswer::Positioned { items, .. } => Source::Positioned(items),
            // a stream function answers bytes when it refused to open
            other => {
                Answer::of(return_ty).read(model, other)?;
                return Err(not_so(path, "did not open"));
            }
        };
        Ok(Items { items: Some(items), lost: 0, ty, model: model.clone() })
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
        let Some(source) = &mut self.items else { return Ok(None) };
        let encoded = match source {
            Source::Plain(items) => items.next().await.transpose().map_err(call_failed)?,
            Source::Positioned(items) => loop {
                match items.next().await.transpose().map_err(call_failed)? {
                    Some(Positioned::Item { value, .. }) => break Some(value),
                    Some(Positioned::Gap { units, .. }) => self.lost = self.lost.saturating_add(units),
                    Some(_) => {}
                    None => break None,
                }
            },
        };
        let Some(encoded) = encoded else {
            self.items = None;
            return Ok(None);
        };
        value(&self.model, &self.ty, &encoded).map(Some)
    }

    /// What went missing before the last item, in the units of the stream: bytes of a stream of bytes, else items. It is
    /// told once.
    pub fn take_lost(&mut self) -> Option<Count<Item, u64>> {
        let lost = core::mem::take(&mut self.lost);
        (lost > 0).then(|| Count::new(lost))
    }
}

/// The hash of the API loaded in a slot; `None` for an empty one.
fn hash_of(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    let MountPresenceOwned::Up { hash, .. } = presence else {
        return None;
    };
    Some(hash.no_docs.hash)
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
    // its item is that of an element, whose index the path lacks
    if command.kind == CommandKind::Array {
        return Err(not_so(path, IS_ARRAY));
    }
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

/// Whether the property `command` at `path` takes `value`: its type, its unit and its names. Nothing is sent.
///
/// # Errors
///
/// [CallFailed] with what it takes.
pub(crate) fn fits(command: &Command, path: &str, value: &Value) -> Result<(), CallFailed> {
    let call = Call { path: path.to_owned(), op: Op::Write(value.clone()) };
    plan(command, &call).map(drop)
}

/// The bytes a write of `value` to the property `command` at `path` sends.
///
/// # Errors
///
/// [CallFailed] when the property does not take it.
pub(crate) fn written_bytes(command: &Command, path: &str, value: &Value) -> Result<Vec<u8>, CallFailed> {
    let call = Call { path: path.to_owned(), op: Op::Write(value.clone()) };
    match plan(command, &call)? {
        (PathOp::Write(encoded), _) => Ok(encoded),
        _ => Err(not_so(path, "is no property")),
    }
}

/// What `call` sends to `command`, and how its answer reads.
fn plan(command: &Command, call: &Call) -> Result<(PathOp, Answer), CallFailed> {
    let model = &command.model;
    match (&command.item.kind, &call.op) {
        (_, Op::Read) if command.kind == CommandKind::Array => Ok((PathOp::Read, Answer::Indices)),
        // its item is that of an element, whose index the path lacks
        _ if command.kind == CommandKind::Array => Err(not_so(&call.path, IS_ARRAY)),
        (ApiItemKindOwned::Method { args, return_ty, .. }, Op::Call(given)) => {
            Ok((PathOp::Call(encoded(model, args, given)?), Answer::of(return_ty.clone())))
        }
        (ApiItemKindOwned::Property { ty, .. }, Op::Read) => Ok((PathOp::Read, Answer::Value(ty.clone()))),
        (ApiItemKindOwned::Property { ty, write_err_ty, .. }, Op::Write(value)) => {
            Ok((PathOp::Write(item(model, &call.path, ty, value)?), Answer::Written(write_err_ty.clone())))
        }
        (ApiItemKindOwned::Stream { ty, is_up: false } | ApiItemKindOwned::FlowSink { ty, .. }, Op::Send(items)) => {
            let items = items.iter().map(|value| sink_item(model, &call.path, ty, value)).collect::<Result<Vec<_>, _>>()?;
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
        ApiItemKindOwned::Trait { .. } => IS_ARRAY,
        _ => "is a stream: open it",
    }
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

/// The value in `encoded`, the bytes of a write to the property at `path` of `model`, as a script reads it; `None` when
/// there is no such property or the bytes are none of its values.
#[must_use]
pub fn written_value(model: &ApiBundleOwned, path: &[u32], encoded: &[u8]) -> Option<Value> {
    match &item_at(model, path)?.kind {
        ApiItemKindOwned::Property { ty, .. } => value(model, ty, encoded).ok(),
        _ => None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::slot::MountChanged;
    use ww_self::PropertyAccess;

    #[test]
    fn a_call_whose_answer_is_lost_may_have_been_done() {
        let lost = [
            ErrorKind::DeadlineExceeded,
            ErrorKind::Unavailable,
            ErrorKind::Cancelled,
            ErrorKind::Internal,
        ];
        for kind in lost {
            assert!(CallFailed::Call(Error::new(kind, "lost".to_owned())).may_have_been_done(), "{kind:?}");
        }
        for kind in [ErrorKind::Denied, ErrorKind::Unimplemented, ErrorKind::Overloaded] {
            assert!(!CallFailed::Call(Error::new(kind, "refused".to_owned())).may_have_been_done(), "{kind:?}");
        }
        let changed = call_failed(MountChanged::new(None, None).into());
        assert!(changed.is_changed() && !changed.may_have_been_done(), "the device never saw it");
        let model = || CallFailed::Model("odd".to_owned());
        assert!(!model().may_have_been_done(), "it was not sent");
        assert!(CallFailed::Unread(Box::new(model())).may_have_been_done(), "it was answered");
        assert!(!CallFailed::Answered("Latched".to_owned()).may_have_been_done(), "the command refused");
    }

    /// The array `items` of what `kind` is.
    fn array_of(kind: ApiItemKindOwned) -> Command {
        let mut model = (*crate::fake_table().command("session.list").expect("a command").model).clone();
        let mut item = model.root.items.iter().find(|item| item.ident == "session").expect("an area").clone();
        item.ident = "items".to_owned();
        item.kind = kind;
        model.root.items = vec![item];
        let mut table = Table::default();
        table.add("", &[], &Arc::new(model));
        let mut command = table.command("items").expect("the item").clone();
        command.kind = CommandKind::Array;
        command
    }

    #[test]
    fn an_array_gives_only_its_indices() {
        let property = ApiItemKindOwned::Property {
            ty: TypeOwned::Bool,
            access: PropertyAccess::ReadWrite { observe: false },
            write_err_ty: None,
            errors: None,
            batched: None,
        };
        let stream = |is_up: bool| ApiItemKindOwned::Stream { ty: TypeOwned::Bool, is_up };
        let refused = |error: CallFailed| assert_eq!(error.to_string(), "`items` is an array: take an element by its index");
        for (kind, op) in [
            (property, Op::Write(Value::Flag(true))),
            (stream(false), Op::Send(vec![Value::Flag(true)])),
        ] {
            let command = array_of(kind);
            let call = |op: Op| Call { path: "items".to_owned(), op };
            refused(plan(&command, &call(op)).err().expect("it would go out without its index"));
            assert!(matches!(plan(&command, &call(Op::Read)), Ok((PathOp::Read, Answer::Indices))), "its indices");
        }
        refused(opening(&array_of(stream(true)), "items", &Args::None).err().expect("no stream has that path"));
    }
}
