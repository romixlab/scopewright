//! The token binds the agent of a tile to the tile and its project (AI-27).

use crate::{Bench, FAKE, Running, until};
use serde_json::{Value, json};
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use sw_agent::{Preset, Seat, Shown, TILE_VARIABLE, TileId, Token, WINDOW_VARIABLE};
use ve_pty::{End, PtySize, Start};

/// An MCP server as an agent starts it, with a tile's token in its environment.
struct Server {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Server {
    /// Starts one for the tile with `token` of `bench`.
    fn start(bench: &Bench, token: &Token) -> Self {
        let mut child = Command::new(FAKE)
            .arg("mcp")
            .env("XDG_RUNTIME_DIR", bench.folder.path())
            .env(WINDOW_VARIABLE, bench.host.window().number().to_string())
            .env(TILE_VARIABLE, token.to_text())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the bridge starts");
        let to = child.stdin.take().expect("piped");
        let from = BufReader::new(child.stdout.take().expect("piped"));
        Self { child, to, from }
    }

    /// Sends `message`; whether the server took it.
    fn send(&mut self, message: &Value) -> bool {
        writeln!(self.to, "{message}").is_ok()
    }

    /// The result of request `id`; `None` once the server closed.
    fn answer(&mut self, id: u64) -> Option<Value> {
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let mut message: Value = serde_json::from_str(&line).expect("one JSON object per line");
            if message.get("id").and_then(Value::as_u64) == Some(id) {
                return Some(message.get_mut("result").expect("not refused").take());
            }
        }
    }

    /// Greets the app; whether it let this one in.
    fn greet(&mut self) -> bool {
        let hello = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "fake-agent", "version": "1.0" },
        });
        self.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello }))
            && self.answer(1).is_some()
            && self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
    }

    /// Who the app says this one is, opened as MCP 2026-07-28 does: `server/discover`, no `initialize`.
    fn discovered(&mut self) -> String {
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "fake-agent", "version": "1.0" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let discover = json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": { "_meta": meta } });
        assert!(self.send(&discover) && self.answer(1).is_some(), "it is let in");
        let call = json!({ "name": "query", "arguments": { "path": "actors.me" }, "_meta": meta });
        assert!(self.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call })), "it runs");
        self.answer(2).expect("an answer").to_string()
    }

    /// Who the app says this one is.
    fn me(&mut self) -> String {
        let call = json!({ "name": "query", "arguments": { "path": "actors.me" } });
        assert!(self.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call })), "it runs");
        self.answer(2).expect("an answer").to_string()
    }

    /// How it ended, once it did.
    fn end(&mut self) -> ExitStatus {
        until("the bridge ends", || self.child.try_wait().expect("ours"))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // one that ended already is not killed
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

/// Seats an agent called "Claude 2" with `token` in a tile of `bench`.
fn seated(bench: &Bench, token: &Token) -> (TileId, Shown) {
    let tile = TileId::random().expect("random numbers");
    let seat = Seat {
        tile,
        session: bench.commands.focused(),
        name: "Claude 2".to_owned(),
        preset: Preset::Claude,
        host: None,
    };
    (tile, bench.commands.agents().sit(seat, token.clone()).expect("there is room"))
}

#[test]
fn an_agent_in_a_tile_joins_under_its_tiles_name() {
    let bench = Bench::new();
    let fake = bench.agent("Claude 2");
    until("the agent's answer", || fake.running.text().contains("ready").then_some(()));
    let text = fake.running.text();
    assert!(text.contains("Fake agent 1.0"), "its screen: {text}");
    assert!(text.contains("Claude 2"), "the session names it after its tile: {text}");
    assert_eq!(bench.commands.agents().seats().len(), 1, "it sits in its tile");
    assert_eq!(fake.session, bench.commands.focused());

    bench.commands.agents().tell(fake.tile, "sw:1 the dip").expect("it takes a line");
    fake.running.pty.send(b"\rquit 3\r").expect("it runs");
    assert_eq!(until("its end", || fake.running.end_of()), End::Code(3));
    assert!(fake.running.text().contains("got sw:1 the dip"), "{}", fake.running.text());
    until("its actor leaves", || (bench.actors().len() == 1).then_some(()));
    drop(fake.shown);
}

#[test]
fn an_agent_that_opens_without_initialize_is_its_tiles_too() {
    let bench = Bench::new();
    let token = Token::random().expect("random numbers");
    let (_tile, _shown) = seated(&bench, &token);
    let mut server = Server::start(&bench, &token);
    let me = server.discovered();
    assert!(me.contains("Claude 2"), "it speaks as the tile's agent: {me}");
}

#[test]
fn two_connections_of_one_program_are_one_agent_and_end_with_it() {
    let bench = Bench::new();
    let token = Token::random().expect("random numbers");
    let (tile, _shown) = seated(&bench, &token);
    let mut one = Server::start(&bench, &token);
    let mut two = Server::start(&bench, &token);
    assert!(one.greet() && two.greet(), "both are let in");
    assert!(one.me().contains("Claude 2") && two.me().contains("Claude 2"), "each speaks as the tile's agent");
    assert_eq!(bench.actors().len(), 2, "the person and one agent: {:?}", bench.actors());

    drop(one);
    assert!(two.me().contains("Claude 2"), "the other goes on");
    assert_eq!(bench.actors().len(), 2, "and stays the agent: {:?}", bench.actors());

    bench.commands.agents().end(tile);
    assert!(!two.end().success(), "its connection closed under it");
    until("the agent leaves", || (bench.actors().len() == 1).then_some(()));
}

#[test]
fn a_token_is_refused_once_its_program_ended() {
    let bench = Bench::new();
    let token = Token::random().expect("random numbers");
    let (tile, _shown) = seated(&bench, &token);
    let mut ended = bench.commands.agents().on_end(&token);
    let running = Running::start(Start::new(FAKE.to_owned(), PtySize { columns: 80, rows: 24 }));
    bench.commands.agents().started(tile, running.clone());
    let mut open = Server::start(&bench, &token);
    assert!(open.greet(), "the program runs");

    until("the program reads", || running.text().contains("ready").then_some(()));
    running.pty.send(b"quit 0\r").expect("it runs");
    assert_eq!(until("its end", || running.end_of()), End::Code(0));
    ended(); // the tile's program calls it on its own thread
    assert!(!open.end().success(), "a connection it left behind closes");
    until("the agent leaves", || (bench.actors().len() == 1).then_some(()));

    let mut late = Server::start(&bench, &token);
    assert!(!late.greet(), "nobody speaks for it any more");
    assert!(!late.end().success());
    assert_eq!(bench.actors().len(), 1, "only the person: {:?}", bench.actors());
}
