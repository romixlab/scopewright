//! The hosts of the MCP face over real sockets, each test in a folder of its own.

mod acts;
mod asks;
mod bridge;
mod host;
mod outside;
mod programs;
mod reach;
mod reads;
mod sees;

use core::time::Duration;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_actors_api::ApprovalFilter;
use sw_commands::Commands;
use sw_fake_device::FakePortwright;
use sw_mcp::McpFace;
use sw_serve::{McpHost, Net, Outside, Window};
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::McpSettings;
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncWrite};

/// The wait after which a condition that never comes fails its test.
const WAIT_MAX: Duration = Duration::from_secs(20);

/// Where agents of other PCs connect in a test.
const OUTSIDE: Outside = Outside { net: Net::Loopback, port: 0 };

/// An app's session with a fake Portwright under `pw0`, and the folder its sockets lie in.
struct Bench {
    commands: Commands,
    device: Arc<FakePortwright>,
    folder: TempDir,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        let device = Arc::new(FakePortwright::new());
        commands.mount("pw0", device.clone()).expect("pw0 is a role");
        let folder = tempfile::tempdir().expect("a scratch folder");
        Self { commands, device, folder }
    }

    /// The folder of the sockets, which the host makes.
    fn dir(&self) -> PathBuf {
        self.folder.path().join("scopewright")
    }

    fn host(&self) -> McpHost {
        McpHost::start(McpFace::new(&self.commands, McpSettings::default()), &self.dir(), OUTSIDE).expect("the host starts")
    }

    /// The project in front, as a grant names it; no test closes one and opens another in its session.
    fn in_front(&self) -> sw_actors::Named<'static> {
        let key = sw_actors::ProjectKey { session: self.commands.focused(), nth: sw_actors::Nth(0) };
        sw_actors::Named { key, name: "the one in front" }
    }

    /// How many actors are in the session, the person included.
    fn actors(&self) -> usize {
        self.commands.actors().list().len()
    }

    /// How many calls wait for the person.
    fn waiting(&self) -> usize {
        let filter = ApprovalFilter { actor: None, pending: true };
        self.commands.actors().approvals(filter, self.commands.now()).len()
    }
}

/// Window `number`.
fn window(number: u8) -> Window {
    Window::new(number).expect("a window's number")
}

/// Waits until `ready`, and fails the test naming `what` when that takes [WAIT_MAX].
async fn until(what: &str, ready: impl Fn() -> bool) {
    let wait = async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    assert!(tokio::time::timeout(WAIT_MAX, wait).await.is_ok(), "never: {what}");
}

/// An agent's MCP client.
struct Agent;

impl ClientHandler for Agent {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(ClientCapabilities::default(), Implementation::new("claude-code", "2.1.0"))
    }
}

type Client = RunningService<RoleClient, Agent>;

/// An agent's session over `stream`.
async fn open(stream: impl AsyncRead + AsyncWrite + Send + 'static) -> Client {
    let (read, write) = tokio::io::split(stream);
    Agent.serve((read, write)).await.expect("the session opens")
}

/// An agent's session over the socket of `host`.
async fn connect(host: &McpHost) -> Client {
    let (stream, _) = ww_local_socket::connect(host.socket()).await.expect("the socket opens");
    open(stream.into_inner()).await
}

/// The call of tool `name` with `args`.
fn call(name: &'static str, args: Value) -> CallToolRequestParams {
    let Value::Object(args) = args else {
        panic!("a tool's arguments are an object")
    };
    CallToolRequestParams::new(name).with_arguments(args)
}

/// Who the session of `client` is.
async fn me(client: &Client) -> Value {
    let result = client.peer().call_tool(call("query", json!({ "path": "actors.me" }))).await.expect("it answers");
    let text = result.content.first().and_then(|block| block.as_text()).expect("text").text.clone();
    serde_json::from_str(&text).expect("a tool answers JSON")
}
