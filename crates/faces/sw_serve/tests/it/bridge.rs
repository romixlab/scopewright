//! The bridge from stdio to the socket, over in-memory pipes in place of stdin and stdout.

use crate::{Bench, me, open, until, window};
use std::path::PathBuf;
use sw_serve::{BridgeError, Window, bridge};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;

/// Bytes the in-memory pipe buffers each way.
const PIPE_BYTES: usize = 64 * 1024;

/// A bridge to the sockets in `dir`, and the agent's end of its stdio.
fn bridged(dir: PathBuf, window: Option<Window>) -> (DuplexStream, JoinHandle<Result<(), BridgeError>>) {
    let (agent, stdio) = tokio::io::duplex(PIPE_BYTES);
    let (input, output) = tokio::io::split(stdio);
    (agent, tokio::spawn(async move { bridge(&dir, window, input, output).await }))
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
    let _two = sw_serve::McpHost::start(start(&second), &first.dir()).expect("the second window");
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
