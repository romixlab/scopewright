//! How a client opens its session: MCP 2026-07-28 has no `initialize`, so `server/discover` or a call comes first. The
//! messages are written by hand, as Claude Code 2.1.357 sends them.

use crate::{Bench, PIPE_BYTES};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};

/// A client that writes its own messages.
struct Raw {
    io: BufReader<DuplexStream>,
    asked: u64,
}

impl Raw {
    /// Connects to the face of `bench`.
    fn new(bench: &Bench) -> Self {
        let (server, client) = tokio::io::duplex(PIPE_BYTES);
        let face = bench.mcp.clone();
        tokio::spawn(async move { face.serve(server).await });
        Self { io: BufReader::new(client), asked: 0 }
    }

    /// Sends `method` with `params` and what 2026-07-28 wants in every request's `_meta`; its number.
    async fn send(&mut self, method: &str, mut params: Value) -> u64 {
        self.asked += 1;
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "claude-code", "version": "2.1.357" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let line = json!({ "jsonrpc": "2.0", "id": self.asked, "method": method, "params": params });
        self.io.write_all(format!("{line}\n").as_bytes()).await.expect("the face reads");
        self.asked
    }

    /// The next answer and the number of its request.
    async fn answer(&mut self) -> (u64, Value) {
        let mut line = String::new();
        self.io.read_line(&mut line).await.expect("the face answers");
        let mut message: Value = serde_json::from_str(&line).expect("one JSON object per line");
        let result = message.get_mut("result").map(Value::take);
        (
            message["id"].as_u64().expect("an answer's number"),
            result.unwrap_or_else(|| panic!("refused: {message}")),
        )
    }
}

/// A `query` that asks who the session says the client is.
fn me() -> Value {
    json!({ "name": "query", "arguments": { "path": "actors.me" } })
}

/// The text a tool answered with.
fn text(result: &Value) -> &str {
    assert_ne!(result["isError"], json!(true), "{result}");
    result["content"][0]["text"].as_str().expect("a text")
}

#[tokio::test]
async fn a_client_that_discovers_joins_and_its_calls_run() {
    let bench = Bench::new().await;
    let mut raw = Raw::new(&bench);
    let asked = raw.send("server/discover", json!({})).await;
    let (id, found) = raw.answer().await;
    assert_eq!(id, asked);
    assert!(found["supportedVersions"].as_array().expect("versions").contains(&json!("2026-07-28")), "{found}");
    raw.send("tools/call", me()).await;
    let (_, first) = raw.answer().await;
    assert!(text(&first).contains("claude-code"), "named by the request's client: {first}");
    raw.send("tools/call", me()).await;
    assert_eq!(text(&raw.answer().await.1), text(&first), "the same actor for every call");
}

#[tokio::test]
async fn calls_that_open_a_session_together_join_one_actor() {
    let bench = Bench::new().await;
    let mut raw = Raw::new(&bench);
    raw.send("tools/call", me()).await;
    raw.send("tools/call", me()).await;
    let (one, two) = (raw.answer().await, raw.answer().await);
    assert_ne!(one.0, two.0, "both calls are answered");
    assert_eq!(text(&one.1), text(&two.1));
}
