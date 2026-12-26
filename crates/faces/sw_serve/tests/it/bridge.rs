//! The bridge from stdio to the socket, over in-memory pipes in place of stdin and stdout.

use crate::{Bench, Client, WAIT_MAX, call, me, open, until, window};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_serve::{BridgeError, Window, bridge};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio::task::JoinHandle;
use ww_api::prelude::MaxLen;

/// Bytes the in-memory pipe buffers each way.
const PIPE_BYTES: usize = 64 * 1024;

/// A bridge to the sockets in `dir`, and the agent's end of its stdio.
fn bridged(dir: PathBuf, window: Option<Window>) -> (DuplexStream, JoinHandle<Result<(), BridgeError>>) {
    bridged_as(dir, (window, None))
}

/// [bridged] for the agent of a tile with its token.
fn bridged_as(dir: PathBuf, to: (Option<Window>, Option<Token>)) -> (DuplexStream, JoinHandle<Result<(), BridgeError>>) {
    let (agent, stdio) = tokio::io::duplex(PIPE_BYTES);
    let (input, output) = tokio::io::split(stdio);
    (agent, tokio::spawn(async move { bridge(&dir, to, input, output).await }))
}

#[tokio::test]
async fn an_agent_over_stdio_is_an_agent_of_the_running_app() {
    let bench = Bench::new();
    let _host = bench.host();
    let (stdio, ended) = bridged(bench.dir(), None);
    let client = open(stdio).await;
    assert!(me(&client).await.to_string().contains("claude-code"), "its own actor");
    drop(client);
    ended.await.expect("no panic").expect("the agent closed stdin: a good end");
    until("the agent leaves", || bench.actors() == 1).await;
}

#[tokio::test]
async fn the_bridge_takes_the_window_asked_for_or_the_first_that_answers() {
    let (first, second) = (Bench::new(), Bench::new());
    let one = first.host();
    let start = |bench: &Bench| sw_mcp::McpFace::new(&bench.commands, sw_settings::McpSettings::default());
    let _two = sw_serve::McpHost::start(start(&second), &first.dir(), crate::OUTSIDE).expect("the second window");
    let (stdio, _ended) = bridged(first.dir(), Some(window(2)));
    let _client = open(stdio).await;
    assert_eq!((first.actors(), second.actors()), (1, 2), "window 2 was asked for");
    drop(one);
    until("window 1 closes", || sw_serve::running(&first.dir()) == [window(2)]).await;
    let (stdio, _ended) = bridged(first.dir(), None);
    let _client = open(stdio).await;
    assert_eq!(second.actors(), 3, "window 2 is the first left");
}

#[tokio::test]
async fn without_a_window_the_bridge_says_to_start_the_app() {
    let bench = Bench::new();
    let (_stdio, ended) = bridged(bench.dir(), None);
    let error = ended.await.expect("no panic").expect_err("no window runs");
    assert_eq!(error.to_string(), "no running Scopewright takes agents: start the app first");
    let _host = bench.host();
    let (_stdio, ended) = bridged(bench.dir(), Some(window(3)));
    let error = ended.await.expect("no panic").expect_err("window 3 does not run");
    assert_eq!(error.to_string(), "no running Scopewright takes agents as window 3");
}

#[tokio::test]
async fn a_window_that_closes_ends_the_bridge_with_an_error() {
    let bench = Bench::new();
    let host = bench.host();
    let (stdio, ended) = bridged(bench.dir(), None);
    let _client = open(stdio).await;
    drop(host);
    let error = ended.await.expect("no panic").expect_err("the app went away");
    assert!(matches!(error, BridgeError::Closed | BridgeError::Lost(_)), "{error:?}");
}

#[tokio::test]
async fn an_agent_that_sends_nothing_ends_the_bridge_with_an_error() {
    let bench = Bench::new();
    let _host = bench.host();
    let (stdio, ended) = bridged(bench.dir(), None);
    drop(stdio);
    let error = ended.await.expect("no panic").expect_err("nobody was at stdin");
    assert!(matches!(error, BridgeError::Unasked), "{error:?}");
    assert!(error.to_string().contains("cmd /c scopewright mcp"), "what to do instead: {error}");
}

/// A program that takes everything.
struct Quiet;

impl Program for Quiet {
    fn end(&self) {}

    fn paste(&self, _line: &str) -> Result<(), TellError> {
        Ok(())
    }
}

/// Runs an agent called "Claude 2" in a tile of `bench`, with `token`.
fn seated(bench: &Bench, token: Token) -> Shown {
    let agents = bench.commands.agents();
    let seat = Seat {
        tile: TileId(1),
        session: bench.commands.focused(),
        name: "Claude 2".to_owned(),
        preset: Preset::Claude,
        host: None,
    };
    let shown = agents.sit(seat, token).expect("room");
    agents.started(TileId(1), Arc::new(Quiet));
    shown
}

#[tokio::test]
async fn an_agent_with_its_tiles_token_has_its_name_until_its_program_ends() {
    let bench = Bench::new();
    let _host = bench.host();
    let shown = seated(&bench, Token::new([3; 16]));
    let (stdio, ended) = bridged_as(bench.dir(), (None, Some(Token::new([3; 16]))));
    let client = open(stdio).await;
    assert!(me(&client).await.to_string().contains("Claude 2"), "the tile's name");
    let (other, _ended) = bridged_as(bench.dir(), (None, Some(Token::new([3; 16]))));
    let _other = open(other).await;
    assert_eq!(bench.actors(), 2, "a second connection is the same agent");

    drop(shown);
    let error = ended.await.expect("no panic").expect_err("the app closed the connection");
    assert!(matches!(error, BridgeError::Closed | BridgeError::Lost(_)), "{error:?}");
    until("the agent leaves", || bench.actors() == 1).await;
}

#[tokio::test]
async fn a_token_of_no_running_tile_is_refused() {
    let bench = Bench::new();
    let _host = bench.host();
    let _shown = seated(&bench, Token::new([3; 16]));
    let (_stdio, ended) = bridged_as(bench.dir(), (None, Some(Token::new([4; 16]))));
    let error = ended.await.expect("no panic").expect_err("a wrong token");
    assert!(matches!(error, BridgeError::Closed | BridgeError::Lost(_)), "{error:?}");
    assert_eq!(bench.actors(), 1, "only the person");
}

/// The bridge of the tile's agent with `token`, and its session.
async fn agent_of(bench: &Bench, token: [u8; 16]) -> (Client, JoinHandle<Result<(), BridgeError>>) {
    let (stdio, ended) = bridged_as(bench.dir(), (None, Some(Token::new(token))));
    (open(stdio).await, ended)
}

/// The project the calls of `client` act on.
async fn project_of(client: &Client) -> SessionId {
    let current = call("query", json!({ "path": "session.current" }));
    let result = client.peer().call_tool(current).await.expect("it answers");
    let text = result.content.first().and_then(|block| block.as_text()).expect("text").text.clone();
    let session: serde_json::Value = serde_json::from_str(&text).expect("a tool answers JSON");
    let id = session.pointer("/Ok/id").and_then(serde_json::Value::as_u64).expect("a session has an id");
    SessionId(u32::try_from(id).expect("an id is a u32"))
}

/// The person opens a second project, which comes to the front.
async fn second_project(bench: &Bench) -> SessionId {
    let person = bench.commands.caller();
    let name = MaxLen::new("bench B".to_owned()).expect("a short name");
    let second = person.session().new(&person.cx(), name).await.expect("room for one more");
    assert_eq!(bench.commands.focused(), second, "it is in front");
    second
}

/// A call of `client` that waits for the person.
async fn waiting_call(bench: &Bench, client: &Client) -> JoinHandle<bool> {
    let peer = client.peer().clone();
    let cycle = json!({ "path": "devices.pw0.plug.vbus_cycle", "args": { "off": "500 ms" } });
    let ran = tokio::spawn(async move {
        let result = peer.call_tool(call("execute", cycle)).await;
        result.is_ok_and(|result| result.is_error != Some(true))
    });
    until("the call waits", || bench.waiting() == 1).await;
    ran
}

/// The app ended the connection behind a bridge.
async fn closed(ended: JoinHandle<Result<(), BridgeError>>) {
    let ended = tokio::time::timeout(WAIT_MAX, ended).await.expect("the app closes the connection");
    let error = ended.expect("no panic").expect_err("the app closed it");
    assert!(matches!(error, BridgeError::Closed | BridgeError::Lost(_)), "{error:?}");
}

#[tokio::test]
async fn half_a_greeting_is_closed_and_blocks_nobody() {
    let bench = Bench::new();
    let host = bench.host();
    let _shown = seated(&bench, Token::new([3; 16]));
    let (half, _) = ww_local_socket::connect(host.socket()).await.expect("the socket opens");
    let mut half = half.into_inner();
    half.write_all(b"SCOPEWRIGHT-TILE 0303").await.expect("half a line");

    let (client, _ended) = agent_of(&bench, [3; 16]).await;
    assert!(me(&client).await.to_string().contains("Claude 2"), "another agent gets in meanwhile");
    let read = tokio::time::timeout(WAIT_MAX, half.read(&mut [0; 1])).await;
    assert_eq!(read.expect("the host closes the half one").unwrap_or(0), 0, "closed unanswered");
    assert_eq!(bench.actors(), 2, "the half one never was an agent");
}

#[tokio::test]
async fn a_token_of_an_ended_program_is_refused() {
    let bench = Bench::new();
    let _host = bench.host();
    drop(seated(&bench, Token::new([3; 16])));
    let (_stdio, ended) = bridged_as(bench.dir(), (None, Some(Token::new([3; 16]))));
    closed(ended).await;
    assert_eq!(bench.actors(), 1, "only the person");
}

#[tokio::test]
async fn both_connections_of_a_tile_end_with_its_program_and_so_does_a_waiting_call() {
    let bench = Bench::new();
    let _host = bench.host();
    let shown = seated(&bench, Token::new([3; 16]));
    let (one, one_ended) = agent_of(&bench, [3; 16]).await;
    let (two, two_ended) = agent_of(&bench, [3; 16]).await;
    assert_eq!(me(&one).await, me(&two).await, "one agent on two connections");
    let ran = waiting_call(&bench, &two).await; // the token alone gives no right: the policy asks

    drop(shown);
    closed(one_ended).await;
    closed(two_ended).await;
    until("the call is withdrawn", || bench.waiting() == 0).await;
    until("the agent leaves", || bench.actors() == 1).await;
    assert!(!ran.await.expect("no panic"), "the call is refused");
    assert!(bench.device.cycles().is_empty(), "and nothing ran");
}

#[tokio::test]
async fn a_running_call_stops_when_its_tiles_program_ends() {
    let bench = Bench::new();
    let _host = bench.host();
    let shown = seated(&bench, Token::new([3; 16]));
    let (client, ended) = agent_of(&bench, [3; 16]).await;
    let followers = || bench.device.consoles()[0].level_followers();
    let before = followers();
    let peer = client.peer().clone();
    let follow = json!({ "path": "devices.pw0.console[0].level", "wait_ms": 30_000 });
    let ran = tokio::spawn(async move { peer.call_tool(call("follow", follow)).await });
    until("the call runs", || followers() > before).await;

    drop(shown);
    closed(ended).await;
    until("the call stops on the device too", || followers() == before).await;
    assert!(ran.await.expect("no panic").is_err(), "it has no answer");
}

#[tokio::test]
async fn a_tiles_agent_acts_on_its_project_with_a_second_one_in_front() {
    let bench = Bench::new();
    let _host = bench.host();
    let _shown = seated(&bench, Token::new([3; 16]));
    let first = bench.commands.focused();
    let (before, _ended) = agent_of(&bench, [3; 16]).await;
    let second = second_project(&bench).await;
    assert_eq!(project_of(&before).await, first, "connected before the second came to the front");
    let (after, _ended) = agent_of(&bench, [3; 16]).await;
    assert_eq!(project_of(&after).await, first, "and connected after");
    assert_eq!(bench.commands.focused(), second, "the person stays where they were");
}

#[tokio::test]
async fn a_closed_project_leaves_the_connections_of_its_tiles() {
    let bench = Bench::new();
    let _host = bench.host();
    let _shown = seated(&bench, Token::new([3; 16]));
    let first = bench.commands.focused();
    let (client, ended) = agent_of(&bench, [3; 16]).await;
    let second = second_project(&bench).await;
    let ran = waiting_call(&bench, &client).await;

    let person = bench.commands.caller();
    person.session().attach(&person.cx(), first).await.expect("it is open");
    person.session().project().discard_and_close(&person.cx()).await.expect("closed");
    until("the call is withdrawn", || bench.waiting() == 0).await;
    assert!(!ran.await.expect("no panic"), "the call is refused");
    assert!(bench.device.cycles().is_empty(), "and nothing ran");
    assert!(!ended.is_finished() && bench.actors() == 2, "the agent stays, {second:?} was open too");
    let refused = client
        .peer()
        .call_tool(call("query", json!({ "path": "session.current" })))
        .await
        .expect("it answers");
    assert_eq!(refused.is_error, Some(true), "it has no default");
    let named = json!({ "path": "session.current", "project": bench.commands.focused().0 });
    let named = client.peer().call_tool(call("query", named)).await.expect("it answers");
    assert_ne!(named.is_error, Some(true), "{named:?}");
}
