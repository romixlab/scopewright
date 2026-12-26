//! The MCP session: its actor, its tools, and the progress it sends while a call waits for a person.

use crate::activity::{Caller, Running};
use crate::calls::{self, Request, Tool};
use crate::catalogue::Page;
use crate::guide::{guide, guide_tool};
use crate::pictures::{Reply, error_content};
use crate::projects::{self, PROJECT, Projects};
use crate::streams;
use crate::{FaceError, Root, catalogue, describe, marks};
use core::future::Future;
use core::num::NonZeroUsize;
use core::pin::pin;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use core::time::Duration;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, DiscoverResult, Implementation, InitializeRequestParams,
    InitializeResult, JsonObject, ListToolsResult, PaginatedRequestParams, ProgressNotificationParam, ProgressToken, ServerCapabilities,
    ServerConfig, Tool as McpTool, ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer, ServerInitializeError};
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{ErrorData, ServerHandler, ServiceExt as _};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::Arc;
use sw_actors::{Actors, Connection, JoinError, Joining, Tile, clipped};
use sw_agent::{Agents, Seat};
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api_types::{ACTOR_NAME_MAX, ActorId, ActorKind, CLIENT_MAX, Face, SessionSpan};
use sw_commands::Commands;
use sw_session_host::Clock;
use sw_settings::{McpSettings, ReplySize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::OnceCell;
use wire_weaver::{CallContext, ConnectionId, SpanId, TraceContext, TraceFlags, TraceId};
use ww_si::{Nanos, Secs};

/// How often a call that waits sends a progress notification, so the client keeps it open.
pub const PROGRESS_EVERY: SessionSpan = Nanos::new(5_000_000_000);

/// How long a client may take to open its session: one that says nothing does not hold a connection.
pub const OPEN_WAIT_MAX: Secs<u32> = Secs::new(30);

/// Most bytes of one message from a client: a longer one is thrown away as it arrives, and answered with an error.
const MESSAGE_MAX: usize = 1024 * 1024;

/// The first connection number the face gives a session; those below are the host's.
const CONNECTION_FIRST: u32 = 1 << 16;

/// Most connection numbers a session tries before it gives up joining.
const JOIN_TRIES_MAX: u32 = 8;

/// The name of an agent whose client names none the actors take.
const NAME_UNNAMED: &str = "mcp-client";

/// Room left in an actor's name for the `#N` the actors add.
const NAME_NUMBER_ROOM: usize = 8;

/// The MCP face over a command API: serves one session per byte stream.
#[derive(Clone)]
pub struct McpFace {
    shared: Arc<Shared>,
}

/// What every session of a face shares.
struct Shared {
    root: Root,
    commands: Commands,
    actors: Arc<Actors>,
    clock: Arc<dyn Clock>,
    next_connection: AtomicU32,
    settings: McpSettings,
}

/// What an agent on another PC than the app is told before the guide (AI-32).
const FAR: &str = "You run on another PC than Scopewright. A path in a call or an answer names a file on the PC of Scopewright, \
which you cannot read.";

/// Why a session ended badly.
#[derive(Debug)]
pub enum ServeError {
    /// The client did not open the session within [OPEN_WAIT_MAX].
    Silent,
    /// The client did not open the session.
    Initialize(Box<ServerInitializeError>),
    /// The session's task failed.
    Session(tokio::task::JoinError),
}

impl core::fmt::Display for ServeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Silent => write!(f, "the client did not open an MCP session within {OPEN_WAIT_MAX}"),
            Self::Initialize(error) => write!(f, "the MCP session did not open: {error}"),
            Self::Session(error) => write!(f, "the MCP session failed: {error}"),
        }
    }
}

impl core::error::Error for ServeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Silent => None,
            Self::Initialize(error) => Some(error.as_ref()),
            Self::Session(error) => Some(error),
        }
    }
}

impl McpFace {
    /// The face of `commands`, which it serves behind their gate, with the limits of `settings` on each call.
    pub fn new(commands: &Commands, settings: McpSettings) -> Self {
        let root = Root::new(commands.clone().served()).with_api(sw_commands::api());
        let shared = Shared {
            root,
            commands: commands.clone(),
            actors: commands.actors().clone(),
            clock: commands.clock().clone(),
            next_connection: AtomicU32::new(CONNECTION_FIRST),
            settings,
        };
        Self { shared: Arc::new(shared) }
    }

    /// The programs in the app's tiles, by whose tokens a host knows them.
    pub fn agents(&self) -> &Agents {
        self.shared.commands.agents()
    }

    /// Serves one MCP session over `stream` until the client closes it; its actor leaves then, and the approvals
    /// it waits for are withdrawn. Dropping the future ends the session the same way.
    ///
    /// The client has [OPEN_WAIT_MAX] to open the session. A message over 1 MiB is refused unread.
    ///
    /// # Errors
    ///
    /// When the client does not open the session, or the session's task failed.
    pub async fn serve<S>(&self, stream: S) -> Result<(), ServeError>
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        self.serve_as(stream, None).await
    }

    /// [Self::serve] for the agent that runs in the tile of `seat` (AI-27): its actor has the tile's name, works by
    /// default in the project it was started for, and is the same on every connection of it. Without a `seat`, an agent of no tile.
    ///
    /// # Errors
    ///
    /// As [Self::serve].
    pub async fn serve_as<S>(&self, stream: S, seat: Option<Seat>) -> Result<(), ServeError>
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (read, write) = tokio::io::split(stream);
        let transport = AsyncRwTransport::new_server(read, write).with_max_line_length(MESSAGE_MAX);
        let joined = Arc::new(Joined { actors: self.shared.actors.clone(), on: OnceCell::new() });
        let session = Session {
            shared: self.shared.clone(),
            seat,
            joined: joined.clone(),
            calls: AtomicU64::new(0),
            running: Running::default(),
            greeted: AtomicBool::new(false),
        };
        let running = tokio::time::timeout(Duration::from(OPEN_WAIT_MAX), session.serve(transport))
            .await
            .map_err(|_| ServeError::Silent)?
            .map_err(|error| ServeError::Initialize(Box::new(error)))?;
        let quit = running.waiting().await;
        joined.leave();
        quit.map(drop).map_err(ServeError::Session)
    }
}

/// The actor a session joined as, which leaves when the session ends.
struct Joined {
    actors: Arc<Actors>,
    on: OnceCell<(Connection, ActorId)>,
}

impl Joined {
    fn leave(&self) {
        if let Some((connection, _)) = self.on.get() {
            self.actors.leave(*connection);
        }
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.leave();
    }
}

/// One MCP session: the handler rmcp calls.
struct Session {
    shared: Arc<Shared>,
    /// The tile the client runs in.
    seat: Option<Seat>,
    joined: Arc<Joined>,
    /// Calls made so far, which number each call's trace.
    calls: AtomicU64,
    /// The calls on their way.
    running: Running,
    /// An answer told what is open.
    greeted: AtomicBool,
}

impl Session {
    /// The session's actor. The first request joins it, named by its `client`: `initialize` up to MCP 2025-11-25; since
    /// 2026-07-28 there is none, and `server/discover` or a call comes first.
    async fn actor(&self, client: Option<Implementation>) -> Result<(Connection, ActorId), ErrorData> {
        let client = client.unwrap_or_else(|| Implementation::new(NAME_UNNAMED, ""));
        self.joined.on.get_or_try_init(|| async { self.join(&client) }).await.copied()
    }

    /// Joins the actors as an agent named after its tile, else after `client`, on a fresh connection.
    fn join(&self, client: &Implementation) -> Result<(Connection, ActorId), ErrorData> {
        let name = clipped(&printable(&client.name), ACTOR_NAME_MAX - NAME_NUMBER_ROOM);
        let name = if name.is_empty() { NAME_UNNAMED.to_owned() } else { name };
        let text = clipped(&printable(&format!("{} {}", client.name, client.version)), CLIENT_MAX);
        let joining = Joining {
            name: self.seat.as_ref().map_or(&name, |seat| &seat.name),
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: Some(&text),
        };
        let mut last = JoinError::ConnectionInUse;
        for _try in 0..JOIN_TRIES_MAX {
            let connection = Connection(self.shared.next_connection.fetch_add(1, Ordering::Relaxed));
            match self.enter(connection, &joining) {
                Ok(actor) => return self.seated(connection).map(|()| (connection, actor)),
                Err(JoinError::ConnectionInUse) => last = JoinError::ConnectionInUse,
                Err(error) => return Err(ErrorData::invalid_request(format!("could not join the session: {error}"), None)),
            }
        }
        Err(ErrorData::internal_error(format!("could not join the session: {last}"), None))
    }

    /// Joins the actors on `connection`, under the tile's name as given or `joining`'s with a number.
    fn enter(&self, connection: Connection, joining: &Joining<'_>) -> Result<ActorId, JoinError> {
        let (actors, now) = (&self.shared.actors, self.shared.clock.now());
        match &self.seat {
            Some(seat) => {
                let tile = match &seat.host {
                    Some(pc) => Tile::far(seat.tile.0, &pc.address),
                    None => Tile::here(seat.tile.0),
                };
                // the app started this program itself; a command the person typed may be any
                let tile = if seat.preset.is_connected() {
                    tile.running(seat.preset.name())
                } else {
                    tile
                };
                actors.join_named(connection, (joining, tile), now)
            }
            None => actors.join(connection, joining, now),
        }
    }

    /// Gives `connection` the default project of the client's tile, if it runs in one.
    fn seated(&self, connection: Connection) -> Result<(), ErrorData> {
        let Some(seat) = &self.seat else { return Ok(()) };
        self.shared.commands.take_seat(ConnectionId(connection.0), seat).map_err(|error| {
            self.shared.actors.leave(connection);
            ErrorData::invalid_request(format!("could not join the session: {error}"), None)
        })
    }

    /// A context for one call: the session's connection and a fresh trace, which the gate keys the call's approval by.
    fn context(&self, connection: Connection) -> CallContext {
        let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        let mut trace_id = [0; 16];
        trace_id[..4].copy_from_slice(&connection.0.to_le_bytes());
        trace_id[4..12].copy_from_slice(&call.to_le_bytes());
        trace_id[12..].copy_from_slice(b"mcp1");
        let trace = TraceContext {
            trace_id: TraceId(trace_id),
            parent_id: SpanId(call.to_le_bytes()),
            flags: TraceFlags::SAMPLED,
        };
        let mut cx = CallContext::local().with_connection(ConnectionId(connection.0));
        cx.trace = Some(trace);
        cx
    }

    /// The projects the calls on `connection` go to.
    fn projects(&self, connection: Connection) -> Projects<'_> {
        Projects {
            commands: &self.shared.commands,
            connection: ConnectionId(connection.0),
            greeted: &self.greeted,
        }
    }

    /// What the tool `name` answers with: JSON, a picture beside it, or a topic of the guide; then the project the call was for.
    async fn run(&self, connection: Connection, name: &str, args: &JsonObject) -> Result<Vec<ContentBlock>, FaceError> {
        if name == "guide" {
            return Ok(vec![ContentBlock::text(guide(args)?)]);
        }
        let projects = self.projects(connection);
        // a batch names the project of each of its calls itself, and the commands are the same in all
        let is_for_one = !matches!(name, "batch" | "list" | "describe");
        let none = JsonObject::new();
        let fixed = projects.fix(&self.context(connection), if is_for_one { args } else { &none })?;
        let mut content = self.answered((connection, &fixed.cx), &projects, name, args).await?;
        content.extend(projects.note(fixed.project.as_ref().filter(|_| is_for_one)));
        Ok(content)
    }

    /// What the tool `name` answers the call of `cx` with, one on `connection`.
    async fn answered(
        &self,
        (connection, cx): (Connection, &CallContext),
        projects: &Projects<'_>,
        name: &str,
        args: &JsonObject,
    ) -> Result<Vec<ContentBlock>, FaceError> {
        let root = &self.shared.root;
        let limits = &self.shared.settings;
        match name {
            "list" => json(list(root, cx, args, limits).await),
            "describe" => json(describe::describe(root, cx, args, limits).await),
            "query" => call(root, cx, Tool::Query, args, limits.reply_max).await,
            "execute" => call(root, cx, Tool::Execute, args, limits.reply_max).await,
            "batch" => json(calls::batch(root, args, limits, projects, || self.context(connection)).await),
            "follow" => json(streams::follow(root, cx, self.shared.clock.as_ref(), args, limits.reply_max).await),
            "send" => json(streams::send(root, cx, args, limits).await),
            _ => Err(FaceError::Request(
                "no such tool: `guide`, `list`, `describe`, `query`, `execute`, `batch`, `follow` and `send` are",
            )),
        }
    }

    /// `work`, with a progress notification on `token` every [PROGRESS_EVERY] while it runs.
    async fn with_progress<F: Future>(&self, work: F, token: Option<ProgressToken>, context: &RequestContext<RoleServer>) -> F::Output {
        let mut work = pin!(work);
        let Some(token) = token else { return work.await };
        let clock = &self.shared.clock;
        let mut ticks = 0_u32;
        loop {
            let Some(at) = clock.now().checked_add(PROGRESS_EVERY) else {
                return work.await;
            };
            tokio::select! {
                out = &mut work => return out,
                () = clock.sleep_until(at) => {}
            }
            ticks = ticks.saturating_add(1);
            let note = ProgressNotificationParam::new(token.clone(), f64::from(ticks)).with_message(self.waiting_on());
            // A client that stopped listening still gets its call's answer, or its cancel ends the call.
            if context.peer.notify_progress(note).await.is_err() {
                return work.await;
            }
        }
    }

    /// What the session's call waits for, in words.
    fn waiting_on(&self) -> String {
        let Some((_, actor)) = self.joined.on.get() else {
            return String::from("running");
        };
        let filter = ApprovalFilter { actor: Some(*actor), pending: true };
        match self.shared.actors.approvals(filter, self.shared.clock.now()).first() {
            Some(approval) => format!("waiting for approval #{} in the Agents panel", approval.id.0),
            None => String::from("running"),
        }
    }
}

/// `answer` as a tool's content.
fn json(answer: Result<Value, FaceError>) -> Result<Vec<ContentBlock>, FaceError> {
    answer.map(|json| Reply::of(json).into_content())
}

/// `text` without control characters, so a client's name cannot fake lines in a panel.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The `list` tool: a page of the commands under `prefix`.
async fn list(root: &Root, cx: &CallContext, args: &JsonObject, limits: &McpSettings) -> Result<Value, FaceError> {
    let page = Page {
        prefix: optional_str(args, "prefix")?.unwrap_or_default(),
        after: optional_str(args, "after")?,
        limit: limit_of(args, limits.list_page_max)?,
        reply_max: limits.reply_max,
    };
    catalogue::list(root, cx, &page).await
}

/// The `query` and `execute` tools: one call.
async fn call(root: &Root, cx: &CallContext, tool: Tool, args: &JsonObject, reply_max: ReplySize) -> Result<Vec<ContentBlock>, FaceError> {
    calls::call(root, cx, tool, &Request::of(args)?, reply_max).await.map(Reply::into_content)
}

/// The `limit` of a `list`, at most `page_max`, which it also is when absent.
fn limit_of(args: &JsonObject, page_max: NonZeroUsize) -> Result<NonZeroUsize, FaceError> {
    let Some(limit) = args.get("limit") else {
        return Ok(page_max);
    };
    let limit = limit.as_u64().ok_or(FaceError::Request("`limit` is a count"))?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let limit = NonZeroUsize::new(limit).ok_or(FaceError::Request("`limit` is at least 1"))?;
    Ok(limit.min(page_max))
}

fn optional_str<'a>(args: &'a JsonObject, key: &'static str) -> Result<Option<&'a str>, FaceError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(FaceError::Request("`prefix`, `after` and `path` are strings")),
    }
}

impl ServerHandler for Session {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder().enable_tools().build();
        let start = sw_api::guide::START;
        let is_far = self.seat.as_ref().is_some_and(|seat| seat.host.is_some());
        let start = format!("{}\n\n{start}", self.shared.commands.front_told());
        let start = if is_far { format!("{FAR}\n\n{start}") } else { start };
        InitializeResult::new(capabilities)
            .with_server_info(Implementation::new("scopewright", env!("CARGO_PKG_VERSION")))
            .with_instructions(start)
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        self.actor(Some(request.client_info.clone())).await?;
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    async fn discover(&self, context: RequestContext<RoleServer>) -> Result<DiscoverResult, ErrorData> {
        self.actor(context.client_info()).await?;
        let versions = self.supported_protocol_versions().into_owned();
        Ok(DiscoverResult::from_server_info(versions, self.get_info()))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools(&self.shared.settings)))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let (connection, actor) = self.actor(context.client_info()).await?;
        let args = request.arguments.unwrap_or_default();
        let token = context.meta.get_progress_token();
        let caller = Caller {
            commands: &self.shared.commands,
            connection,
            actor,
            seat: self.seat.as_ref(),
        };
        let _shown = self.running.begin(caller, &request.name, &args);
        let call = marks::tool_call(&request.name, &args);
        let work = self.with_progress(self.run(connection, &request.name, &args), token, &context);
        // A cancelled request drops the call and its span: an approval it waits for is withdrawn and nothing runs.
        let outcome = tokio::select! {
            outcome = call.in_future_with(work, |call, outcome| {
                marks::tool_call_ended(call, if outcome.is_ok() { "ok" } else { "error" });
            }) => outcome,
            () = context.ct.cancelled() => return Err(ErrorData::invalid_request("the call was cancelled", None)),
        };
        let result = match outcome {
            Ok(content) => CallToolResult::success(content),
            Err(error) => CallToolResult::error(error_content(&error)),
        };
        Ok(result.into())
    }
}

/// The tools, whose schemas and texts name `limits`.
fn tools(limits: &McpSettings) -> Vec<McpTool> {
    let call = json!({
        "path": { "type": "string", "description": "The command's dotted path, as `list` names it." },
        "args": { "type": "object", "description": "A method's arguments by name, as `describe` gives them." },
        "value": { "description": "A property's new value; leave it out to read the property." },
        PROJECT: projects::schema()
    });
    let read = ToolAnnotations::new().read_only(true).destructive(false);
    let acting = ToolAnnotations::new().read_only(false).destructive(true);
    vec![
        guide_tool(read.clone()),
        tool(
            "list",
            "Lists the commands by dotted path with their effects and a summary, each area first; pages with `after`.",
            json!({
                "type": "object",
                "properties": {
                    "prefix": { "type": "string", "description": "Only paths that start with it: `capture`, `devices.pw0`." },
                    "after": { "type": "string", "description": "The `next` of the page before." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": limits.list_page_max }
                }
            }),
            read.clone(),
        ),
        describe::describe_tool(limits, read.clone()),
        tool(
            "query",
            "Runs a command that only reads, or reads a property; refuses any other.",
            json!({
                "type": "object", "properties": call, "required": ["path"]
            }),
            read.clone(),
        ),
        tool(
            "execute",
            "Runs any command, or writes a property with `value`. One that acts may wait for a person's approval.",
            json!({
                "type": "object", "properties": call, "required": ["path"]
            }),
            acting.clone(),
        ),
        tool(
            "batch",
            format!("Runs up to {} calls in order, stopping at the first that fails.", limits.batch_max),
            json!({
                "type": "object",
                "properties": {
                    "calls": {
                        "type": "array",
                        "maxItems": limits.batch_max,
                        "items": { "type": "object", "properties": call, "required": ["path"] }
                    },
                    PROJECT: projects::schema()
                },
                "required": ["calls"]
            }),
            acting.clone(),
        ),
        streams::follow_tool(read),
        streams::send_tool(limits, acting),
    ]
}

pub(crate) fn tool(name: &'static str, description: impl Into<Cow<'static, str>>, schema: Value, annotations: ToolAnnotations) -> McpTool {
    let Value::Object(schema) = schema else {
        unreachable!("each tool's schema is written as an object")
    };
    McpTool::new(name, description, Arc::new(schema)).with_annotations(annotations)
}
