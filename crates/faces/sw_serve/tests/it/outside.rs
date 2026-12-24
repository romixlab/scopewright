//! The way in from other PCs (AI-32), over loopback in place of a tailnet.

use crate::{Bench, me, open, until};
use std::net::SocketAddr;
use std::sync::Arc;
use sw_agent::{Opened, Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_serve::{BridgeError, far_bridge};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio::net::TcpStream;
use tokio::task::{JoinHandle, JoinSet};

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
    let agents = bench.commands.agents();
    let seat = Seat {
        tile: TileId(tile.into()),
        session: bench.commands.focused(),
        name: "Claude@build".to_owned(),
        preset: Preset::Claude,
        host: host.map(str::to_owned),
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
    let shown = seated(&bench, 3, Some("build"));
    let door = opened(&bench);
    let (stdio, ended) = bridged(door.address, 3);
    let client = open(stdio).await;
    assert!(me(&client).await.to_string().contains("Claude@build"), "the tile's name");
    let info = client.peer_info().expect("it opened");
    let guide = info.instructions.as_deref().expect("a guide");
    assert!(guide.starts_with("You run on another PC"));
    assert!(guide.chars().count() <= 4096, "a client may cut more, as Claude Code does");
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
        let line = format!("SCOPEWRIGHT-TILE {}\n", Token::new([token; 16]).to_text());
        assert!(is_turned_away(door.address, line.as_bytes()).await, "the token of tile {token}");
    }
    assert_eq!(bench.actors(), 1, "only the person");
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
