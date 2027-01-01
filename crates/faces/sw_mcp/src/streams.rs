//! Streams and sinks by path (AI-11): `follow` takes a stream's items for a while, a counted or reliable one from
//! where a cursor left off; `send` writes items into a sink. Both go to the served root, so the gate rules on the
//! open and on each item sent.

use crate::calls::{codec, encoded_args, measured, reads_only, size_of, told, value_json};
use crate::catalogue::{self, LookupError, Named, Target};
use crate::projects::{self, PROJECT};
use crate::server::tool;
use crate::{FaceError, Oversized, Root};
use core::num::NonZeroUsize;
use futures_lite::StreamExt as _;
use rmcp::model::{Tool as McpTool, ToolAnnotations};
use serde_json::{Map, Value, json};
use sw_api::DeviceChanged;
use sw_api_types::SessionSpan;
use sw_session_host::Clock;
use sw_settings::{McpSettings, ReplySize};
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::{Error, ItemStream, item_source};
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use ww_self::{ApiItemKindOwned, ApiItemOwned, Delivery, TypeOwned};
use ww_si::{Millis, Nanos};

/// Longest a `follow` takes items after the stream opened.
pub const FOLLOW_WAIT_MAX: Millis<u32> = Millis::new(30_000);

/// How long a `follow` takes items when it names no `wait_ms`.
const FOLLOW_WAIT_DEFAULT: Millis<u32> = Millis::new(1_000);

/// Most items, gaps and breaks of the link in one `follow`.
pub const FOLLOW_ITEMS_MAX: NonZeroUsize = NonZeroUsize::new(1000).expect("1000 is above 0");

/// Room kept in a reply for what surrounds the items: the session, the cursor, the flags.
const ENVELOPE_ROOM: ReplySize = ReplySize::new(512);

/// One `follow` as an agent writes it.
struct Follow<'a> {
    path: &'a str,
    args: Option<&'a Value>,
    from: Option<Cursor>,
    limit: NonZeroUsize,
    wait: Millis<u32>,
}

impl<'a> Follow<'a> {
    fn of(object: &'a Map<String, Value>) -> Result<Self, FaceError> {
        let path = object.get("path").and_then(Value::as_str).ok_or(FaceError::Request("`path` is a string"))?;
        if object
            .keys()
            .any(|key| !["path", "args", "from", "limit", "wait_ms", PROJECT].contains(&key.as_str()))
        {
            return Err(FaceError::Request("`follow` takes only `path`, `args`, `from`, `limit`, `wait_ms` and `project`"));
        }
        let from = object.get("from").filter(|from| !from.is_null()).map(cursor_of).transpose()?;
        let limit = match object.get("limit").filter(|limit| !limit.is_null()) {
            None => FOLLOW_ITEMS_MAX,
            Some(limit) => {
                let limit = limit.as_u64().and_then(|limit| usize::try_from(limit).ok()).and_then(NonZeroUsize::new);
                limit.ok_or(FaceError::Request("`limit` is a count of at least 1"))?.min(FOLLOW_ITEMS_MAX)
            }
        };
        let wait = match object.get("wait_ms").filter(|wait| !wait.is_null()) {
            None => FOLLOW_WAIT_DEFAULT,
            Some(wait) => {
                let wait = wait.as_u64().ok_or(FaceError::Request("`wait_ms` is a count of milliseconds"))?;
                Millis::new(u32::try_from(wait).unwrap_or(u32::MAX).min(FOLLOW_WAIT_MAX.get()))
            }
        };
        Ok(Self { path, args: object.get("args"), from, limit, wait })
    }
}

/// The cursor an agent gives back: `{ "session": .., "pos": .. }`, as a `follow` answered it in `next`.
fn cursor_of(value: &Value) -> Result<Cursor, FaceError> {
    let bad = FaceError::Request("`from` is `{ \"session\": n, \"pos\": n }`, the `next` of a follow before");
    let session = value.get("session").and_then(Value::as_u64).and_then(|session| u32::try_from(session).ok());
    let pos = value.get("pos").and_then(Value::as_u64);
    match (session, pos) {
        (Some(session), Some(pos)) => Ok(Cursor { session, pos }),
        _ => Err(bad),
    }
}

/// A stream as `follow` opens it: the request, and what comes back.
struct Opening {
    op: PathOp,
    types: Types,
}

/// The types an opened stream's bytes are read with.
struct Types {
    /// The type of each item's bytes: an entry of a batch for a batched stream.
    item: TypeOwned,
    /// The type of the stream function's result, `None` without one.
    opened: Option<TypeOwned>,
}

/// Takes the items of the stream `args` names for at most its wait, as `cx`'s actor, and answers them as JSON.
pub(crate) async fn follow(
    root: &Root,
    cx: &CallContext,
    clock: &dyn Clock,
    args: &Map<String, Value>,
    reply_max: ReplySize,
) -> Result<Value, FaceError> {
    let follow = Follow::of(args)?;
    let target = catalogue::resolve(root, cx, follow.path).await?;
    let Opening { op, types } = opening(&target, &follow)?;
    let answer = target.request(root, cx, op).await?;
    let deadline = clock.now().checked_add(span_of(follow.wait)).ok_or(FaceError::Request("`wait_ms` is too long"))?;
    let until = Until { clock, deadline, room: Room::of(&follow, reply_max) };
    let model = &target.model;
    let (mut reply, opened) = taken(answer, &types, &target, &until).await?;
    if let (Some(ty), false) = (&types.opened, opened.is_empty()) {
        reply.insert("opened".to_owned(), told(model, ty, value_json(model, ty, &opened)?));
    }
    fitting(Value::Object(reply), reply_max)
}

/// The items `answer` brings `until` it stops, as the reply tells them, and the bytes its open answered.
async fn taken(answer: PathAnswer, types: &Types, target: &Target, until: &Until<'_>) -> Result<(Map<String, Value>, Vec<u8>), FaceError> {
    let item = |bytes: &[u8]| value_json(&target.model, &types.item, bytes).map(|json| measured(&target.path, json));
    match answer {
        PathAnswer::Positioned { opened, items } => Ok((positioned(items, until, item).await?, opened)),
        PathAnswer::Stream { opened, items } => Ok((plain(items, until, item).await?, opened)),
        // a stream function that refused its open: only its error came
        PathAnswer::Bytes(refused) if types.opened.is_some() => Ok((nothing(), refused)),
        PathAnswer::Bytes(_) | PathAnswer::Observed(_) | PathAnswer::Api(_) => {
            Err(FaceError::model("the stream answered a value, not items"))
        }
    }
}

/// The reply of a stream that ended before an item.
fn nothing() -> Map<String, Value> {
    let mut reply = Map::new();
    reply.insert("items".to_owned(), json!([]));
    ending(&mut reply, false, Some(Ok(())));
    reply
}

/// `reply` if it is at most `reply_max` as text.
fn fitting(reply: Value, reply_max: ReplySize) -> Result<Value, FaceError> {
    let size = size_of(&reply);
    if size > reply_max {
        return Err(FaceError::TooBig { what: Oversized::Reply, size, max: reply_max });
    }
    Ok(reply)
}

/// The request that opens or resumes the stream `target` names.
fn opening(target: &Target, follow: &Follow<'_>) -> Result<Opening, FaceError> {
    let not = |what| Err(LookupError::NotCommand { path: target.path.clone(), what }.into());
    let item = stream_of(target)?;
    if let ApiItemKindOwned::Stream { ty, .. } = &item.kind {
        if follow.args.is_some() || follow.from.is_some() {
            return not("a plain stream: it takes no `args` and no `from`");
        }
        return Ok(Opening {
            op: PathOp::Open(Vec::new()),
            types: Types { item: ty.clone(), opened: None },
        });
    }
    let Some(stream) = item.kind.as_stream_fn() else {
        return not("no stream: call it with `query` or `execute`");
    };
    let item_ty = stream.path_item_ty(&target.model).map_err(|error| FaceError::Model(error.into()))?;
    let opened = stream.return_ty.cloned();
    let op = match follow.from {
        Some(_) if stream.delivery == Delivery::Plain => return not("a plain stream: it takes no `from`"),
        Some(_) if follow.args.is_some() => return not("a stream resumed with the `args` of its open: give `from` alone"),
        Some(cursor) => PathOp::Resume(cursor),
        None => PathOp::Open(encoded_args(&target.model, stream.args, follow.args)?),
    };
    Ok(Opening { op, types: Types { item: item_ty, opened } })
}

/// The stream `target` names, refused for anything but a stream that only reads.
fn stream_of(target: &Target) -> Result<&ApiItemOwned, FaceError> {
    let not = |what| Err(LookupError::NotCommand { path: target.path.clone(), what }.into());
    let Named::Item(item) = &target.named else {
        return not("an array: `follow` takes a stream");
    };
    match &item.kind {
        ApiItemKindOwned::Stream { is_up: true, .. } | ApiItemKindOwned::StreamFn { .. } => {}
        ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::FlowSink { .. } => return not("a sink: write to it with `send`"),
        _ => return not("no stream: call it with `query` or `execute`"),
    }
    let effects = catalogue::item_effects(item);
    if !reads_only(effects) {
        let effects = effects.names().collect::<Vec<_>>().join(", ");
        let instead = "`follow` opens streams that only read";
        return Err(FaceError::NotRead { path: target.path.clone(), effects, instead });
    }
    Ok(item)
}

fn span_of(wait: Millis<u32>) -> SessionSpan {
    Nanos::new(i64::from(wait.get()) * 1_000_000)
}

/// How much one `follow` takes.
struct Room {
    limit: NonZeroUsize,
    size_max: ReplySize,
    /// The limit of the whole reply, which a refusal names.
    reply_max: ReplySize,
}

impl Room {
    fn of(follow: &Follow<'_>, reply_max: ReplySize) -> Self {
        let size_max = ReplySize::new(reply_max.get().saturating_sub(ENVELOPE_ROOM.get()));
        Self { limit: follow.limit, size_max, reply_max }
    }
}

/// When a `follow` stops: at its deadline or with its room full.
struct Until<'a> {
    clock: &'a dyn Clock,
    deadline: sw_api_types::SessionTime,
    room: Room,
}

/// What a `follow` took so far.
struct Taken {
    entries: Vec<Value>,
    size: ReplySize,
    /// It stopped at its limit or its size, with items left.
    more: bool,
}

impl Taken {
    fn new() -> Self {
        Self { entries: Vec::new(), size: ReplySize::new(0), more: false }
    }

    /// Keeps `entry` if it fits `room`; `false` when it did not, and the follow stops.
    ///
    /// # Errors
    ///
    /// [FaceError::TooBig] for a first entry that no reply has room for: another follow would not take it either.
    fn keep(&mut self, entry: Value, room: &Room) -> Result<bool, FaceError> {
        let size = size_of(&entry) + ReplySize::new(1);
        if self.entries.is_empty() && size > room.size_max {
            return Err(FaceError::TooBig { what: Oversized::Item, size, max: room.reply_max });
        }
        if self.entries.len() >= room.limit.get() || self.size + size > room.size_max {
            self.more = true;
            return Ok(false);
        }
        self.size += size;
        self.entries.push(entry);
        Ok(true)
    }
}

/// How a stream's next item came.
enum Next<T> {
    Item(T),
    Failed(Error),
    Ended,
    Waited,
}

/// The next item of `items`, or [Next::Waited] at the deadline of `until`; an item ready at the deadline still comes.
async fn next<T>(items: &mut ItemStream<T>, until: &Until<'_>) -> Next<T> {
    tokio::select! {
        biased;
        item = items.next() => match item {
            Some(Ok(item)) => Next::Item(item),
            Some(Err(error)) => Next::Failed(error),
            None => Next::Ended,
        },
        () = until.clock.sleep_until(until.deadline) => Next::Waited,
    }
}

/// The items of a plain stream: their values in order, and whether it ended.
async fn plain(
    mut items: ItemStream<Vec<u8>>,
    until: &Until<'_>,
    read: impl Fn(&[u8]) -> Result<Value, FaceError>,
) -> Result<Map<String, Value>, FaceError> {
    let mut taken = Taken::new();
    let end = loop {
        match next(&mut items, until).await {
            Next::Item(bytes) => {
                let value = read(&bytes).unwrap_or_else(|error| unreadable(&error));
                if !taken.keep(value, &until.room)? {
                    break None;
                }
            }
            Next::Failed(error) => break Some(Err(error)),
            Next::Ended => break Some(Ok(())),
            Next::Waited => break None,
        }
    };
    let mut reply = Map::new();
    reply.insert("items".to_owned(), Value::Array(taken.entries));
    ending(&mut reply, taken.more, end);
    Ok(reply)
}

/// The items of a counted or reliable stream: its session, each item at its position, its gaps, and the cursor to
/// resume from.
async fn positioned(
    mut items: ItemStream<Positioned<Vec<u8>>>,
    until: &Until<'_>,
    read: impl Fn(&[u8]) -> Result<Value, FaceError>,
) -> Result<Map<String, Value>, FaceError> {
    let mut taken = Taken::new();
    let mut reply = Map::new();
    let mut cursor: Option<Cursor> = None;
    let end = loop {
        let item = match next(&mut items, until).await {
            Next::Item(item) => item,
            Next::Failed(error) => break Some(Err(error)),
            Next::Ended => break Some(Ok(())),
            Next::Waited => break None,
        };
        if let Positioned::Session(session) = &item {
            reply.insert("session".to_owned(), session_json(session));
            cursor = Some(Cursor {
                session: session.session,
                pos: session.resume_from.unwrap_or(session.live_from),
            });
            continue;
        }
        let Some(entry) = entry(&item, &read) else { continue };
        if !taken.keep(bounded(entry, &until.room), &until.room)? {
            break None;
        }
        if let (Some(cursor), Some(pos)) = (cursor.as_mut(), after(&item)) {
            cursor.pos = pos;
        }
    };
    reply.insert("items".to_owned(), Value::Array(taken.entries));
    if let Some(cursor) = cursor {
        reply.insert("next".to_owned(), json!({ "session": cursor.session, "pos": cursor.pos }));
    }
    ending(&mut reply, taken.more, end);
    Ok(reply)
}

/// `entry`, its value replaced by the reason where no reply has room for it: the cursor goes past it, so a reader is
/// told of it once and is not stuck before it.
fn bounded(mut entry: Value, room: &Room) -> Value {
    let size = size_of(&entry);
    if let Some(value) = entry.get_mut("value").filter(|_| size >= room.size_max) {
        *value = unreadable(&FaceError::TooBig { what: Oversized::Item, size, max: room.reply_max });
    }
    entry
}

/// What stands in place of an item that cannot be told, for `why`.
fn unreadable(why: &FaceError) -> Value {
    json!({ "unreadable": why.to_string() })
}

/// Notes how a `follow` stopped: `more` when it left items, `ended` when the stream ended, `error` when it failed.
fn ending(reply: &mut Map<String, Value>, more: bool, end: Option<Result<(), Error>>) {
    reply.insert("more".to_owned(), Value::Bool(more));
    reply.insert("ended".to_owned(), Value::Bool(end.is_some()));
    if let Some(Err(error)) = end {
        reply.insert("error".to_owned(), Value::String(format!("{:?}: {}", error.kind(), DeviceChanged::words(&error))));
    }
}

fn session_json(session: &Session) -> Value {
    json!({
        "session": session.session,
        "oldest": session.oldest,
        "live_from": session.live_from,
        "resume_from": session.resume_from,
        "ended": session.ended,
    })
}

/// An item, a gap or a break of the link as JSON; `None` for what a reader needs not see.
fn entry(item: &Positioned<Vec<u8>>, read: &impl Fn(&[u8]) -> Result<Value, FaceError>) -> Option<Value> {
    match item {
        Positioned::Item { pos, units, t, run, value, .. } => {
            let mut entry = Map::new();
            entry.insert("pos".to_owned(), json!(pos));
            if *units != 1 {
                entry.insert("units".to_owned(), json!(units));
            }
            if let Some(t) = t {
                entry.insert("t".to_owned(), Value::String(t.to_string()));
            }
            if *run == Run::Backfill {
                entry.insert("backfill".to_owned(), Value::Bool(true));
            }
            let value = read(value).unwrap_or_else(|error| unreadable(&error));
            entry.insert("value".to_owned(), value);
            Some(Value::Object(entry))
        }
        Positioned::Gap { run, at, units, cause } => {
            let cause = match cause {
                Cause::Device => "device",
                Cause::Link => "link",
                Cause::Store => "store",
                Cause::Host => "host",
            };
            Some(json!({ "gap": { "at": at, "units": units, "cause": cause, "backfill": *run == Run::Backfill } }))
        }
        Positioned::Disconnected => Some(json!({ "disconnected": true })),
        _ => None,
    }
}

/// The position after `item`, where a resume goes on; `None` for what has no position.
fn after(item: &Positioned<Vec<u8>>) -> Option<u64> {
    match item {
        Positioned::Item { pos, units, .. } => Some(pos.saturating_add(*units)),
        Positioned::Gap { at, units, .. } => Some(at.saturating_add(*units)),
        _ => None,
    }
}

/// Writes the items `args` names into its sink, in order, as `cx`'s actor; the gate asks for each item.
pub(crate) async fn send(root: &Root, cx: &CallContext, args: &Map<String, Value>, limits: &McpSettings) -> Result<Value, FaceError> {
    let (path, items) = sending(args, limits)?;
    let target = catalogue::resolve(root, cx, path).await?;
    let ty = sink_of(&target)?;
    let model = &target.model;
    let encoded = items
        .iter()
        .map(|item| {
            let value = codec(model).from_json(item, ty).map_err(FaceError::Json)?;
            sw_tree::value::encode_item(&value, ty, model).map_err(|error| FaceError::Model(Box::new(error)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sent = encoded.len();
    let op = PathOp::Sink(item_source(futures_lite::stream::iter(encoded)));
    target.request(root, cx, op).await?;
    Ok(json!({ "sent": sent }))
}

/// The path and the items of a `send`, at most [McpSettings::batch_max] of them.
fn sending<'a>(args: &'a Map<String, Value>, limits: &McpSettings) -> Result<(&'a str, &'a [Value]), FaceError> {
    let path = args.get("path").and_then(Value::as_str).ok_or(FaceError::Request("`path` is a string"))?;
    if args.keys().any(|key| !["path", "items", PROJECT].contains(&key.as_str())) {
        return Err(FaceError::Request("`send` takes only `path`, `items` and `project`"));
    }
    let items = args.get("items").and_then(Value::as_array).ok_or(FaceError::Request("`items` is a list"))?;
    if items.is_empty() || items.len() > limits.batch_max.get() {
        return Err(FaceError::Count { of: "items", max: limits.batch_max });
    }
    Ok((path, items))
}

/// The type of the items of the sink `target` names, refused for anything but a sink.
fn sink_of(target: &Target) -> Result<&TypeOwned, FaceError> {
    let not = |what| Err(LookupError::NotCommand { path: target.path.clone(), what }.into());
    let Named::Item(item) = &target.named else {
        return not("an array: `send` takes a sink");
    };
    match &item.kind {
        ApiItemKindOwned::Stream { ty, is_up: false } | ApiItemKindOwned::FlowSink { ty, .. } => Ok(ty),
        ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::StreamFn { .. } => not("a stream: read it with `follow`"),
        _ => not("no sink: call it with `execute`"),
    }
}

/// The `follow` tool, with the annotations of a tool that reads.
pub(crate) fn follow_tool(read: ToolAnnotations) -> McpTool {
    tool(
        "follow",
        format!(
            "Takes a stream's items for `wait_ms` (at most {} ms) or up to `limit` items. A counted or reliable \
             stream answers its items at their positions, its gaps, and `next`: give it as `from` to go on.",
            FOLLOW_WAIT_MAX.get()
        ),
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The stream's dotted path, as `list` names it." },
                "args": { "type": "object", "description": "A stream function's arguments by name, as `describe` gives their schema." },
                "from": {
                    "type": "object",
                    "description": "The `next` of a follow before: go on from there, with the arguments of that open.",
                    "properties": { "session": { "type": "integer" }, "pos": { "type": "integer" } },
                    "required": ["session", "pos"]
                },
                "limit": { "type": "integer", "minimum": 1, "maximum": FOLLOW_ITEMS_MAX },
                "wait_ms": { "type": "integer", "minimum": 0, "maximum": FOLLOW_WAIT_MAX.get() },
                PROJECT: projects::schema()
            },
            "required": ["path"]
        }),
        read,
    )
}

/// The `send` tool, whose schema names `limits`, with the annotations of a tool that acts.
pub(crate) fn send_tool(limits: &McpSettings, acting: ToolAnnotations) -> McpTool {
    tool(
        "send",
        format!(
            "Writes up to {} items into a sink, in order. Each item may wait for a person's approval.",
            limits.batch_max
        ),
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The sink's dotted path, as `list` names it." },
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": limits.batch_max,
                    "description": "The items, each a value of the sink's type, as `describe` gives its schema."
                },
                PROJECT: projects::schema()
            },
            "required": ["path", "items"]
        }),
        acting,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::stream;
    use sw_api_types::SessionTime;
    use sw_commands::Tick;
    use wire_weaver::call::{BoxFuture, item_stream};

    /// A clock on which no time passes: the stream's own end stops the follow.
    struct StillClock;

    impl Clock for StillClock {
        fn now(&self) -> SessionTime {
            SessionTime::new(Nanos::new(0))
        }

        fn wall_zero(&self) -> Tick {
            Tick(0)
        }

        fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn a_counted_item_no_reply_has_room_for_is_told_and_passed() {
        let texts = ["small".to_owned(), "x".repeat(600), "after".to_owned()];
        let items = (0..).zip(texts).map(|(pos, text)| Positioned::item(pos, text.into_bytes()));
        let all: Vec<_> = [Positioned::Session(Session::new(7, 0))].into_iter().chain(items).map(Ok).collect();
        let room = Room {
            limit: FOLLOW_ITEMS_MAX,
            size_max: ReplySize::new(500),
            reply_max: ReplySize::new(1012),
        };
        let read = |bytes: &[u8]| Ok(json!(String::from_utf8_lossy(bytes)));
        let until = Until {
            clock: &StillClock,
            deadline: SessionTime::new(Nanos::new(1)),
            room,
        };
        let reply = positioned(item_stream(stream::iter(all)), &until, read).await.expect("a reply");
        let items = reply["items"].as_array().expect("the items");
        assert_eq!((&items[0]["value"], &items[2]["value"]), (&json!("small"), &json!("after")));
        let why = items[1]["value"]["unreadable"].as_str().expect("why it is not here");
        assert!(why.contains("1012"), "the limit is named: {why}");
        assert_eq!(reply["next"], json!({ "session": 7, "pos": 3 }), "the next follow goes on after all three");
        assert_eq!(reply["ended"], true);
    }
}
