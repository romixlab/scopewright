//! The MCP face as an agent's client drives it: an rmcp client over an in-memory pipe, the command API behind its
//! gate, a fake Portwright under role `pw0`, a device that counts under `nb0` and the person at the app.

mod abilities;
mod activity;
mod arranger;
mod calls;
mod catalogue;
mod cost;
mod coverage;
mod films;
mod guide;
mod guide_devices;
mod held;
mod limits;
mod marks;
mod opening;
mod panels;
mod pictures;
mod projects;
mod questions;
mod samples;
mod slots;
mod streams;
mod unbuilt;
mod updates;

use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation, NumberOrString, ProgressNotificationParam,
    ProgressToken, RequestParamsMeta as _,
};
use rmcp::service::{NotificationContext, RunningService};
use rmcp::{ClientHandler, RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api_types::{ApprovalOwned, SessionTime};
use sw_commands::{Commands, Limits, Served};
use sw_fake_device::{FakeNumbers, FakePortwright};
use sw_mcp::McpFace;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock, Threads};
use sw_settings::{McpSettings, ScriptsSettings};
use tokio::sync::mpsc;
use tokio::time::Instant;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// Most progress notifications a test client keeps unread; those after them are dropped.
const NOTES_MAX: usize = 64;

/// Bytes the in-memory pipe buffers each way.
const PIPE_BYTES: usize = 64 * 1024;

/// The session clock on tokio's clock, which the tests pause.
struct TokioClock {
    zero: Instant,
    /// The test's runtime: the thread of a script, which is none of its own, waits on it for an approval.
    runtime: tokio::runtime::Handle,
}

impl Clock for TokioClock {
    fn now(&self) -> SessionTime {
        let nanos = i64::try_from(self.zero.elapsed().as_nanos()).expect("a test runs for less than 292 years");
        SessionTime::new(Nanos::new(nanos))
    }

    /// A day after the Unix epoch, before which nothing has a place: a capture that ends now began earlier.
    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(86_400_000_000_000)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let nanos = u64::try_from(at.raw()).unwrap_or(0);
        let _in_it = self.runtime.enter();
        Box::pin(tokio::time::sleep_until(self.zero + Duration::from_nanos(nanos)))
    }
}

/// The agent's MCP client: it names itself and keeps the progress notifications it gets.
struct Agent {
    notes: mpsc::Sender<ProgressNotificationParam>,
}

impl ClientHandler for Agent {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(ClientCapabilities::default(), Implementation::new("claude-code", "2.1.0"))
    }

    async fn on_progress(&self, params: ProgressNotificationParam, _context: NotificationContext<RoleClient>) {
        // a test that waits for none reads none: the first ones stay
        drop(self.notes.try_send(params));
    }
}

/// The app with a fake Portwright under `pw0`, a device that counts under `nb0`, and an agent connected over MCP.
struct Bench {
    commands: Commands,
    served: Arc<Served>,
    device: Arc<FakePortwright>,
    numbers: Arc<FakeNumbers>,
    mcp: McpFace,
    client: RunningService<RoleClient, Agent>,
    notes: mpsc::Receiver<ProgressNotificationParam>,
    face: tokio::task::JoinHandle<Result<(), sw_mcp::ServeError>>,
}

impl Bench {
    async fn new() -> Self {
        Self::with(McpSettings::default()).await
    }

    /// [Self::new] with a face of `settings`.
    async fn with(settings: McpSettings) -> Self {
        Self::made(settings, |actors, clock| Commands::new(actors, clock, Arc::new(Threads), [7; 16])).await
    }

    /// [Self::new] with projects and files in `folder`.
    async fn on_files(folder: &Path) -> Self {
        let folders = sw_paths::Folders::under(folder.to_owned());
        Self::made(McpSettings::default(), |actors, clock| {
            Commands::on_files(actors, clock, Arc::new(Threads), folders, [7; 16], Limits::default()).expect("an untitled project")
        })
        .await
    }

    /// The bench on the commands `make` gives over the actors and the clock.
    async fn made(settings: McpSettings, make: impl FnOnce(Arc<Actors>, Arc<TokioClock>) -> Commands) -> Self {
        let clock = Arc::new(TokioClock { zero: Instant::now(), runtime: tokio::runtime::Handle::current() });
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = make(Arc::new(actors), clock);
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        let device = Arc::new(FakePortwright::new());
        commands.mount("pw0", device.clone()).expect("pw0 is a role");
        let numbers = Arc::new(FakeNumbers::new());
        commands.mount("nb0", numbers.clone()).expect("nb0 is a role");
        let served = Arc::new(commands.clone().served());
        let mcp = McpFace::new(&commands, settings);
        let face = mcp.clone();
        let (server_io, client_io) = tokio::io::duplex(PIPE_BYTES);
        let face = tokio::spawn(async move { face.serve(server_io).await });
        let (notes_tx, notes) = mpsc::channel(NOTES_MAX);
        let client = Agent { notes: notes_tx }.serve(client_io).await.expect("the session opens");
        Self { commands, served, device, numbers, mcp, client, notes, face }
    }

    /// The tool `name` with `args`; its result, a tool error included.
    async fn call(&self, name: &'static str, args: Value) -> CallToolResult {
        self.client.peer().call_tool(params(name, args)).await.expect("the tool answers")
    }

    /// The JSON a tool answered with; panics on a tool error.
    async fn ok(&self, name: &'static str, args: Value) -> Value {
        let result = self.call(name, args).await;
        assert_ne!(result.is_error, Some(true), "{name} failed: {}", text(&result));
        serde_json::from_str(&text(&result)).expect("a tool answers JSON")
    }

    /// The text of a tool's error; panics when the tool succeeded.
    async fn error(&self, name: &'static str, args: Value) -> String {
        let result = self.call(name, args).await;
        assert_eq!(result.is_error, Some(true), "{name} succeeded: {}", text(&result));
        text(&result)
    }

    /// The approvals still pending.
    async fn pending(&self) -> Vec<ApprovalOwned> {
        let filter = ApprovalFilter { actor: None, pending: true };
        let pending = self.served.actors().approvals(&CallContext::local(), filter).await.expect("readable");
        pending.into_inner()
    }
}

/// The parameters of a call of tool `name`, with a progress token.
fn params(name: &'static str, args: Value) -> CallToolRequestParams {
    let Value::Object(args) = args else {
        panic!("a tool's arguments are an object")
    };
    let mut params = CallToolRequestParams::new(name).with_arguments(args);
    params.set_progress_token(ProgressToken(NumberOrString::Number(1)));
    params
}

/// The text a tool answered, without the mark that it is data.
fn text(result: &CallToolResult) -> String {
    texts(result).first().copied().unwrap_or_default().to_owned()
}

/// Every text block of `result`.
fn texts(result: &CallToolResult) -> Vec<&str> {
    result.content.iter().filter_map(|block| block.as_text()).map(|text| text.text.as_str()).collect()
}

/// `devices.pw0.plug.vbus_cycle` for 500 ms, as an agent writes it.
fn cycle() -> Value {
    json!({ "path": "devices.pw0.plug.vbus_cycle", "args": { "off": "500 ms" } })
}
