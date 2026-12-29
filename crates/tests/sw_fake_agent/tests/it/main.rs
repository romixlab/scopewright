//! The whole path of an agent in a tile, with the fake agent as the program: the pseudo terminal, the MCP server it
//! starts, the socket, the gate, and the tile headless through `egui_kittest`.
//!
//! One file per writer of the wave; what they share is here.
#![cfg(unix)]

mod ask;
mod binding;
mod far_cards;
mod inherited;
mod linked;
mod remote;
mod strip;
mod tile;

use core::time::Duration;
use egui_kittest::Harness;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;
use sw_actors::{Actors, Settings};
use sw_agent::{Conversation, Launch, Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use sw_mcp::McpFace;
use sw_serve::{McpHost, Net, Outside};
use sw_session_host::{Clock as _, SystemClock, Tasks, Threads};
use sw_settings::McpSettings;
use tempfile::TempDir;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_pty::{End, Pty, PtySize, Sink, Start};
use ve_terminal::{Access, Report, SharedTerminal, Size};
use ve_widget::Widget as _;

/// Where agents of other PCs connect in a test.
const OUTSIDE: Outside = Outside { net: Net::Loopback, port: 0 };

/// The fake agent.
const FAKE: &str = env!("CARGO_BIN_EXE_sw_fake_agent");

/// The wait after which a condition that never comes fails its test.
const WAIT_MAX: Duration = Duration::from_secs(20);

/// Waits until `ready` answers, and fails the test naming `what` when that takes [WAIT_MAX].
fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(got) = ready() {
            return got;
        }
        assert!(start.elapsed() < WAIT_MAX, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An app's session that takes agents on a socket in a folder of its own.
struct Bench {
    commands: Commands,
    host: McpHost,
    folder: TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::on(Arc::new(Threads))
    }

    /// A bench whose work in the background runs on `tasks`.
    fn on(tasks: Arc<dyn Tasks>) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, tasks, [7; 16]);
        let folder = tempfile::tempdir().expect("a scratch folder");
        let dir = folder.path().join("ww/scopewright");
        std::fs::create_dir_all(folder.path().join("ww")).expect("the runtime folder");
        commands.agents().keep_projects_in(folder.path().join("projects"));
        let host = McpHost::start(McpFace::new(&commands, McpSettings::default()), &dir, OUTSIDE).expect("the host starts");
        Self { commands, host, folder }
    }

    /// The names of the actors in the session, the person first.
    fn actors(&self) -> Vec<String> {
        self.commands.actors().list().iter().map(|actor| actor.name.as_str().to_owned()).collect()
    }

    /// Starts the fake agent as the program of a tile called `name`, connected to this session.
    fn agent(&self, name: &str) -> Fake {
        let agents = self.commands.agents();
        let token = Token::random().expect("random numbers");
        let tile = TileId::random().expect("random numbers");
        let typed = ["--server", FAKE, "mcp"].map(str::to_owned);
        let command = sw_agent::command(&Launch {
            preset: Preset::Other,
            program: Path::new(FAKE),
            typed: &typed,
            app: Path::new(FAKE),
            window: Some(self.host.window().number()),
            token: &token,
            conversation: &Conversation::New(String::new()),
            greets: false,
        });
        let session = self.commands.focused();
        let seat = Seat {
            tile,
            session,
            name: name.to_owned(),
            preset: Preset::Other,
            host: None,
        };
        let shown = agents.sit(seat, token).expect("there is room");
        let mut start = Start::new(FAKE.to_owned(), PtySize { columns: 80, rows: 24 });
        start.args = command.args;
        start.env = command.env.into_iter().collect();
        start.env.insert("XDG_RUNTIME_DIR".to_owned(), self.folder.path().display().to_string());
        let running = Running::start(start);
        agents.started(tile, running.clone());
        Fake { tile, session, running, shown }
    }

    /// The agent tile, as it opens in the app, in a window of its own.
    fn tile(&self) -> Harness<'static, AgentWidget> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let commands = self.commands.clone();
        let mut cx = None;
        let ui = move |widget: &mut AgentWidget, ui: &mut egui::Ui| {
            let cx = cx.get_or_insert_with(|| {
                let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
                widget.init(&cx);
                cx
            });
            widget.logic(cx);
            widget.ui(ui, cx, egui::Id::unique("tile"));
        };
        let mut h = sw_ui_testkit::settled(egui::vec2(760.0, 480.0), manual, ui, AgentWidget::default());
        ve_theme::setup(&h.ctx);
        h.run_steps(4);
        h
    }
}

/// The fake agent running in a tile.
struct Fake {
    tile: TileId,
    session: SessionId,
    running: Arc<Running>,
    /// The tile's hold: the program ends once it is dropped.
    shown: Shown,
}

/// The program in its pseudo terminal, and what it said.
struct Running {
    screen: SharedTerminal,
    pty: Pty,
    said: Arc<Mutex<Said>>,
}

#[derive(Default)]
struct Said {
    reports: Vec<Report>,
    ended: Option<End>,
}

struct Feed {
    screen: SharedTerminal,
    said: Arc<Mutex<Said>>,
}

impl Sink for Feed {
    fn output(&mut self, bytes: &[u8]) -> Vec<u8> {
        let reports = self.screen.feed(bytes);
        self.said.lock().unwrap_or_else(PoisonError::into_inner).reports.extend(reports);
        Vec::new()
    }

    fn ended(&mut self, end: End) {
        self.said.lock().unwrap_or_else(PoisonError::into_inner).ended = Some(end);
    }
}

impl Running {
    fn start(start: Start) -> Arc<Self> {
        let screen = SharedTerminal::new(Size { columns: 80, rows: 24 }, Access::PROGRAM);
        let said = Arc::new(Mutex::new(Said::default()));
        let feed = Feed { screen: screen.clone(), said: Arc::clone(&said) };
        let pty = ve_pty::start(start, feed).expect("the fake agent starts");
        Arc::new(Self { screen, pty, said })
    }

    /// The text on the screen, its lines cut at their last character.
    fn text(&self) -> String {
        let shot = self.screen.with(|terminal| terminal.snapshot());
        shot.rows.iter().map(|row| row.text().trim_end().to_owned() + "\n").collect()
    }

    /// How it ended, once it did.
    fn end_of(&self) -> Option<End> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner).ended.clone()
    }
}

impl Program for Running {
    fn end(&self) {
        let _ended = self.pty.end();
    }

    fn paste(&self, text: &str) -> Result<(), TellError> {
        self.pty.send(text.as_bytes()).map_err(|error| match error {
            ve_pty::SendError::Ended => TellError::Ended,
            ve_pty::SendError::Full | ve_pty::SendError::TooLong => TellError::Busy,
        })
    }
}
