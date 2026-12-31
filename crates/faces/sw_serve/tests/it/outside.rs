//! The way in from other PCs (AI-32), over loopback in place of a tailnet.

use crate::{Bench, me, open, until};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use sw_agent::{Opened, OtherPc, Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{KeepsOwned, NotKept};
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_serve::{BridgeError, far_bridge};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio::net::TcpStream;
use tokio::task::{JoinHandle, JoinSet};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The character that makes a project's name longest where an agent is told it: three bytes, written as `\u{200b}`.
const LONGEST_TOLD: &str = "\u{200b}";

/// A program that takes everything.
struct Quiet;

impl Program for Quiet {
    fn end(&self) {}

    fn paste(&self, _line: &str) -> Result<(), TellError> {
        Ok(())
    }
}

/// Runs an agent in tile `tile` of `bench`, on `host`, with the token `[tile; 16]`.
pub(crate) fn seated(bench: &Bench, tile: u8, host: Option<&str>) -> Shown {
    let pc = |pc: &str| OtherPc { short: pc.to_owned(), address: pc.to_owned(), is_typed: false };
    seated_on(bench, tile, host.map(pc))
}

/// [seated] on the PC `host`.
fn seated_on(bench: &Bench, tile: u8, host: Option<OtherPc>) -> Shown {
    let agents = bench.commands.agents();
    let seat = Seat {
        tile: TileId(tile.into()),
        session: bench.commands.focused(),
        name: "Claude@build".to_owned(),
        preset: Preset::Claude,
        host,
    };
    let shown = agents.sit(seat, Token::new([tile; 16])).expect("room");
    agents.started(TileId(tile.into()), Arc::new(Quiet));
    shown
}

pub(crate) fn opened(bench: &Bench) -> Opened {
    bench.commands.agents().door().expect("the host gave one").open().expect("it opens")
}

/// The bridge of the agent with the token `[token; 16]`.
pub(crate) fn bridged(address: SocketAddr, token: u8) -> (DuplexStream, JoinHandle<Result<(), BridgeError>>) {
    let (agent, stdio) = tokio::io::duplex(64 * 1024);
    let (input, output) = tokio::io::split(stdio);
    (agent, tokio::spawn(far_bridge(address, Token::new([token; 16]), input, output)))
}

/// What a yes for always to a question of Claude on another PC is kept for, where the person typed its command or not.
async fn keeps(is_typed: bool) -> KeepsOwned {
    let bench = crate::reach::on_files();
    let _host = bench.host();
    let pc = OtherPc {
        short: "build".to_owned(),
        address: "ann@build".to_owned(),
        is_typed,
    };
    let _shown = seated_on(&bench, 3, Some(pc));
    let door = opened(&bench);
    let (stdio, _ended) = bridged(door.address, 3);
    let client = open(stdio).await;
    let args = json!({ "name": "a", "to": "b" });
    let read = async {
        until("a call waits", || bench.waiting() == 1).await;
        let filter = ApprovalFilter { actor: None, pending: true };
        let keeps = bench.commands.actors().approvals(filter, bench.commands.now()).remove(0).keeps;
        crate::acts::says_no(&bench, "layouts.rename").await;
        keeps
    };
    let (_, keeps) = tokio::join!(crate::reach::ask(&client, "execute", "layouts.rename", args), read);
    keeps
}

#[tokio::test(flavor = "multi_thread")]
async fn a_typed_command_on_another_pc_gets_no_yes_for_always() {
    let own = keeps(false).await;
    assert!(matches!(&own, KeepsOwned::For { program } if program.as_str() == "Claude"), "{own:?}");
    assert_eq!(keeps(true).await, KeepsOwned::Not { why: NotKept::NoAgent });
}

/// Whether the app closes a connection that says `first`, without a word.
async fn is_turned_away(address: SocketAddr, first: &[u8]) -> bool {
    let mut stream = TcpStream::connect(address).await.expect("the port is open");
    let _written = stream.write_all(first).await;
    let mut answer = Vec::new();
    let _ended = stream.read_to_end(&mut answer).await;
    answer.is_empty()
}

#[tokio::test]
async fn an_agent_on_another_pc_joins_with_its_token_and_is_told_where_it_is() {
    let bench = Bench::new();
    let _host = bench.host();
    let served = bench.commands.clone().served();
    let longest = MaxLen::new(LONGEST_TOLD.repeat(21)).expect("63 bytes");
    served
        .session()
        .project()
        .rename(&CallContext::local(), longest)
        .await
        .expect("an untitled project takes a name");
    let shown = seated(&bench, 3, Some("build"));
    let door = opened(&bench);
    let (stdio, ended) = bridged(door.address, 3);
    let client = open(stdio).await;
    assert!(me(&client).await.to_string().contains("Claude@build"), "the tile's name");
    let info = client.peer_info().expect("it opened");
    let guide = info.instructions.as_deref().expect("a guide");
    assert!(guide.starts_with("Scopewright records"), "a client may show the first line alone: {guide}");
    let (text, front) = guide.rsplit_once("\n\n").expect("the project comes last");
    assert!(front.starts_with("In front as you started: project ") && front.contains("\\u{200b}"), "{front}");
    let (_, far) = text.rsplit_once("\n\n").expect("a line before it");
    assert!(far.starts_with("You run on another PC"), "{far}");
    let chars = guide.chars().count();
    assert!(chars <= 4096, "a client may cut more, as Claude Code does: {chars} characters");
    drop(shown);
    assert!(ended.await.expect("no panic").is_err(), "the app closed the connection with the program's end");
    until("the agent leaves", || bench.actors() == 1).await;
}

#[tokio::test]
async fn nothing_gets_in_without_the_token_of_an_agent_on_another_pc() {
    let bench = Bench::new();
    let _host = bench.host();
    let (_here, _there) = (seated(&bench, 3, None), seated(&bench, 4, Some("build")));
    let door = opened(&bench);
    let hello = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    assert!(is_turned_away(door.address, &[hello.as_slice(), b"\n"].concat()).await, "MCP without a token");
    for token in [3, 5] {
        let (_stdio, ended) = bridged(door.address, token);
        assert!(matches!(ended.await.expect("no panic"), Err(BridgeError::Closed)), "the token of tile {token}");
    }
    let line = format!("SCOPEWRIGHT-TILE {}\n", Token::new([4; 16]).to_text());
    assert!(is_turned_away(door.address, line.as_bytes()).await, "a token said is none proven");
    assert_eq!(bench.actors(), 1, "only the person");
}

#[tokio::test]
async fn who_knows_a_tokens_label_alone_gets_an_answer_and_no_session() {
    let bench = Bench::new();
    let _host = bench.host();
    let _there = seated(&bench, 4, Some("build"));
    let door = opened(&bench);
    let mut stream = TcpStream::connect(door.address).await.expect("the port is open");
    let (label, nonce) = (Token::new([4; 16]).label(), Token::new([1; 16]).to_text());
    let said = format!("SCOPEWRIGHT-AGENT {label} {nonce}\nSCOPEWRIGHT-PROOF {}\n", "0".repeat(64));
    stream.write_all(said.as_bytes()).await.expect("it listens");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.expect("text");
    assert!(answer.starts_with("SCOPEWRIGHT-APP ") && answer.lines().count() == 1, "{answer}");
    assert_eq!(bench.actors(), 1, "only the person");
}

#[tokio::test]
async fn the_bridge_tells_whoever_else_listens_nothing_of_the_agent() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("it has one");
    let (mut stdio, ended) = bridged(address, 4);
    stdio.write_all(b"from the agent\n").await.expect("room");
    let (mut stream, _) = listener.accept().await.expect("it connects");
    let mut heard = vec![0; 1024];
    let len = stream.read(&mut heard).await.expect("the first line");
    let answer = format!("SCOPEWRIGHT-APP {} {}\n", Token::new([1; 16]).to_text(), "0".repeat(64));
    stream.write_all(answer.as_bytes()).await.expect("it reads");
    assert!(matches!(ended.await.expect("no panic"), Err(BridgeError::Stranger(at)) if at == address));
    heard.truncate(len);
    stream.read_to_end(&mut heard).await.expect("it closed");
    let heard = String::from_utf8(heard).expect("text");
    assert!(heard.starts_with("SCOPEWRIGHT-AGENT ") && heard.lines().count() == 1, "{heard}");
    assert!(!heard.contains(&Token::new([4; 16]).to_text()));
}

#[tokio::test]
async fn the_right_token_gets_in_whatever_else_came_from_its_address() {
    let bench = Bench::new();
    let _host = bench.host();
    let _there = seated(&bench, 4, Some("build"));
    let door = opened(&bench);
    let address = door.address;
    let wrong: JoinSet<bool> = (0..20).map(|_| is_turned_away(address, b"GET / HTTP/1.1\r\n")).collect();
    assert!(wrong.join_all().await.into_iter().all(|is_away| is_away));
    // More that say nothing than there are places for connections without a token.
    let mut silent = Vec::new();
    for _ in 0..100 {
        silent.push(TcpStream::connect(door.address).await.expect("the port is open"));
    }
    let (stdio, _) = bridged(door.address, 4);
    assert!(me(&open(stdio).await).await.to_string().contains("Claude@build"));
    drop(silent);
}

#[tokio::test]
async fn the_port_is_open_only_while_a_tile_holds_it() {
    let bench = Bench::new();
    let host = bench.host();
    let (first, second) = (opened(&bench), opened(&bench));
    let address = first.address;
    assert_eq!(address, second.address, "one port for all tiles");
    drop(first);
    assert!(TcpStream::connect(address).await.is_ok(), "the second tile holds it");
    drop(second);
    let mut is_closed = false;
    for _ in 0..200 {
        is_closed = TcpStream::connect(address).await.is_err();
        if is_closed {
            break;
        }
        tokio::time::sleep(core::time::Duration::from_millis(5)).await;
    }
    assert!(is_closed, "the last one closed it");
    drop(host);
    assert!(bench.commands.agents().door().is_err(), "an app that takes no agents has no door");
}
