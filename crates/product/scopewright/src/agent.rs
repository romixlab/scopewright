//! The connection to a running window: the MCP server that agents use, over the window's socket. The window lists the
//! command in its Agents panel and rules its calls as those of any agent.
//!
//! What the window answers is bounded and checked: a window of another version may answer otherwise.

use super::told::Told;
use core::time::Duration;
use serde_json::{Map, Value, json};
use sw_serve::{BridgeError, Window, bridge, own_bridge};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use vc_ui::{Exit, ExitError};

/// The version of the protocol it speaks.
const PROTOCOL: &str = "2025-06-18";
/// Bytes on their way to the window and back.
const PIPE_BYTES: usize = 64 * 1024;
/// The longest line taken: the window's answers are far shorter.
const LINE_BYTES_MAX: usize = 4 * 1024 * 1024;
/// The longest silence: a call that takes longer, or waits for the person, is told of every few seconds.
const SILENCE_MAX: Duration = Duration::from_secs(30);
/// How the window tells that a call waits for the person.
const WAITS: &str = "waiting for approval";

/// An end of the pipe in memory between this program and the bridge.
type Input = ReadHalf<DuplexStream>;
/// The other direction of [Input].
type Output = WriteHalf<DuplexStream>;

/// What a tool of the window answered.
pub(super) struct Reply {
    /// Its JSON, as the tool gives it.
    pub(super) json: Value,
    /// The picture beside it, as base64 of a PNG file.
    pub(super) picture: Option<String>,
}

/// A connection to a window.
pub(super) struct Agent {
    from_app: BufReader<Input>,
    to_app: Output,
    bridge: Option<JoinHandle<Result<(), BridgeError>>>,
    /// The line being read: a read that is given up goes on here.
    line: Vec<u8>,
    /// The number of the last request.
    asked: u64,
    /// The project the calls are for, by its number; `None`: the calls are of no project.
    project: Option<Value>,
    /// What was said last of a call that waits.
    waiting: String,
}

impl Agent {
    /// Connects to `window` as `name`, which the Agents panel shows, and as the agent of no tile.
    pub(super) async fn connect(name: &str, window: Window, told: &Told<'_>) -> Result<Self, ExitError> {
        let dir = sw_serve::socket_dir()
            .map_err(|error| Exit::FAILURE.error("the folder of the windows' sockets cannot be used").with_source(error))?;
        let road = move |input: Input, output: Output| async move { bridge(&dir, (Some(window), None), input, output).await };
        Self::over(name, road, told).await
    }

    /// Connects as `name` the way `scopewright mcp` does: to `window`, else to the app of the tile this program runs in, as that
    /// tile's agent, else to the lowest-numbered window.
    pub(super) async fn connect_as_mcp(name: &str, window: Option<Window>, told: &Told<'_>) -> Result<Self, ExitError> {
        Self::over(name, move |input: Input, output: Output| own_bridge(window, input, output), told).await
    }

    /// Connects as `name` over `road`, which carries a pipe to the window.
    async fn over<R, F>(name: &str, road: R, told: &Told<'_>) -> Result<Self, ExitError>
    where
        R: FnOnce(Input, Output) -> F,
        F: Future<Output = Result<(), BridgeError>> + Send + 'static,
    {
        let (own, stdio) = tokio::io::duplex(PIPE_BYTES);
        let (input, output) = tokio::io::split(stdio);
        let bridge = tokio::spawn(road(input, output));
        let (from_app, to_app) = tokio::io::split(own);
        let mut agent = Self {
            from_app: BufReader::new(from_app),
            to_app,
            bridge: Some(bridge),
            line: Vec::new(),
            asked: 0,
            project: None,
            waiting: String::new(),
        };
        let client = json!({ "name": name, "version": env!("CARGO_PKG_VERSION") });
        let hello = json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": client });
        agent.request("initialize", &hello, told).await?;
        agent.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await?;
        Ok(agent)
    }

    /// The calls from now on are for the project of this number.
    pub(super) fn go_on_in(&mut self, project: Value) {
        self.project = Some(project);
    }

    /// Reads by the command `path`.
    pub(super) async fn query(&mut self, path: &str, args: Value, told: &Told<'_>) -> Result<Value, ExitError> {
        self.call("query", (path, args), told).await
    }

    /// Acts by the command `path`: the window may ask the person first.
    // spirit-level: allow(near-duplicate-fns) `query` only reads and this acts: which one a call site needs shows in its name
    pub(super) async fn execute(&mut self, path: &str, args: Value, told: &Told<'_>) -> Result<Value, ExitError> {
        self.call("execute", (path, args), told).await
    }

    async fn call(&mut self, tool: &str, (path, args): (&str, Value), told: &Told<'_>) -> Result<Value, ExitError> {
        let mut arguments = Map::from_iter([("path".to_owned(), json!(path)), ("args".to_owned(), args)]);
        if let Some(project) = &self.project {
            arguments.insert("project".to_owned(), project.clone());
        }
        let reply = self.tool(tool, (path, arguments), told).await?;
        answered(path, reply.json)
    }

    /// Calls `tool` of the window with `arguments`, which are about `what`: a command, or the tool itself.
    pub(super) async fn tool(
        &mut self,
        tool: &str,
        (what, arguments): (&str, Map<String, Value>),
        told: &Told<'_>,
    ) -> Result<Reply, ExitError> {
        // a token has the window tell what the call waits for
        let params = json!({ "name": tool, "arguments": arguments, "_meta": { "progressToken": what } });
        let mut result = self.request("tools/call", &params, told).await?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            return Err(refused(what, text));
        }
        let json = serde_json::from_str(text).map_err(|error| strange(what).with_source(error))?;
        let blocks = result.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten();
        let picture = blocks.filter(|block| block["type"] == "image").find_map(|block| match block["data"].take() {
            Value::String(data) => Some(data),
            _ => None,
        });
        Ok(Reply { json, picture })
    }

    /// Sends the request `method` and waits for its result.
    async fn request(&mut self, method: &str, params: &Value, told: &Told<'_>) -> Result<Value, ExitError> {
        self.asked = self.asked.saturating_add(1);
        let id = self.asked;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await?;
        loop {
            let mut message = self.receive().await?;
            if let Some(asked) = message["method"].as_str() {
                let is_progress = asked == "notifications/progress";
                if is_progress {
                    self.say_waiting(message["params"]["message"].as_str().unwrap_or_default(), told);
                } else if !message["id"].is_null() {
                    // the window asks nothing this command could answer, but it must not wait for it
                    let error = json!({ "code": -32601, "message": "not supported" });
                    self.send(&json!({ "jsonrpc": "2.0", "id": message["id"], "error": error })).await?;
                }
                continue;
            }
            if message["id"] != id {
                // the late answer to a request that was given up
                continue;
            }
            if let Some(why) = message["error"]["message"].as_str() {
                return Err(refused(method, why));
            }
            return Ok(message["result"].take());
        }
    }

    /// Says once that a call waits for the person.
    fn say_waiting(&mut self, what: &str, told: &Told<'_>) {
        if what.starts_with(WAITS) && what != self.waiting {
            what.clone_into(&mut self.waiting);
            told.warn(what);
        }
    }

    async fn send(&mut self, message: &Value) -> Result<(), ExitError> {
        let line = format!("{message}\n");
        let sent = timeout(SILENCE_MAX, self.to_app.write_all(line.as_bytes())).await;
        match sent {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(self.lost().await),
            Err(_) => Err(silent()),
        }
    }

    /// The next message of the window.
    async fn receive(&mut self) -> Result<Value, ExitError> {
        let room = LINE_BYTES_MAX.saturating_sub(self.line.len());
        let mut bounded = (&mut self.from_app).take(u64::try_from(room).unwrap_or(u64::MAX));
        let read = timeout(SILENCE_MAX, bounded.read_until(b'\n', &mut self.line)).await;
        if read.is_err() {
            return Err(silent());
        }
        if self.line.last() != Some(&b'\n') {
            return Err(if self.line.len() >= LINE_BYTES_MAX {
                Exit::FAILURE.error("the window answered with a line that has no end")
            } else {
                self.lost().await
            });
        }
        let message = serde_json::from_slice(&self.line);
        self.line.clear();
        message.map_err(|error| Exit::FAILURE.error("the window answered with no JSON").with_source(error))
    }

    /// Why the connection ended.
    async fn lost(&mut self) -> ExitError {
        let lost = Exit::FAILURE.error("the connection to the window ended");
        let Some(bridge) = self.bridge.take() else { return lost };
        match timeout(SILENCE_MAX, bridge).await {
            Ok(Ok(Err(why))) => Exit::FAILURE.error(why.to_string()),
            _ => lost,
        }
    }
}

/// What the answer to the command `path` holds: the value of a call that went well, or that of a property.
pub(super) fn answered(path: &str, mut answer: Value) -> Result<Value, ExitError> {
    let Some(fields) = answer.as_object_mut() else { return Ok(answer) };
    if let Some(error) = fields.get("Err") {
        let why = fields.get("means").and_then(Value::as_str).map_or_else(|| error.to_string(), str::to_owned);
        return Err(refused(path, &why));
    }
    let value = fields.remove("Ok");
    Ok(value.unwrap_or(answer))
}

fn refused(path: &str, why: &str) -> ExitError {
    Exit::FAILURE.error(format!("the window refused {path}: {why}"))
}

/// The error for an answer to `path` that this version does not read.
pub(super) fn strange(path: &str) -> ExitError {
    Exit::FAILURE.error(format!("the window's answer to {path} does not read: it may be of another version"))
}

fn silent() -> ExitError {
    Exit::FAILURE.error(format!("the window did not answer for {} s", SILENCE_MAX.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::answered;
    use serde_json::json;

    #[test]
    fn an_answer_is_its_value_and_a_refusal_its_words() {
        assert_eq!(answered("a.b", json!({ "Ok": [1] })).expect("well"), json!([1]));
        assert_eq!(answered("a.b", json!([{ "id": 1 }])).expect("a property"), json!([{ "id": 1 }]));
        assert_eq!(answered("a.b", json!({ "zero": 1 })).expect("a property"), json!({ "zero": 1 }));
        let refused = answered("a.b", json!({ "Err": "Unfit", "means": "It does not fit." })).expect_err("refused");
        assert!(refused.to_string().contains("It does not fit."), "{refused}");
    }
}
