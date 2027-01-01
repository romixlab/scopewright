//! The connection to a running window: the MCP server that agents use, over the window's socket. The window lists the
//! command in its Agents panel and rules its calls as those of any agent.
//!
//! What the window answers is bounded and checked: a window of another version may answer otherwise.

use super::told::Told;
use core::time::Duration;
use serde_json::{Value, json};
use sw_serve::{BridgeError, Window, bridge};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use vc_ui::{Exit, ExitError};

/// What the command is called in the Agents panel.
const NAME: &str = "scopewright export";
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

/// A connection to a window.
pub(super) struct Agent {
    from_app: BufReader<ReadHalf<DuplexStream>>,
    to_app: WriteHalf<DuplexStream>,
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
    /// Connects to `window`.
    pub(super) async fn connect(window: Window, told: &Told<'_>) -> Result<Self, ExitError> {
        let dir = sw_serve::socket_dir()
            .map_err(|error| Exit::FAILURE.error("the folder of the windows' sockets cannot be used").with_source(error))?;
        let (own, stdio) = tokio::io::duplex(PIPE_BYTES);
        let (input, output) = tokio::io::split(stdio);
        let bridge = tokio::spawn(async move { bridge(&dir, (Some(window), None), input, output).await });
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
        let client = json!({ "name": NAME, "version": env!("CARGO_PKG_VERSION") });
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
        let mut arguments = json!({ "path": path, "args": args });
        if let (Some(project), Some(arguments)) = (&self.project, arguments.as_object_mut()) {
            arguments.insert("project".to_owned(), project.clone());
        }
        // a token has the window tell what the call waits for
        let params = json!({ "name": tool, "arguments": arguments, "_meta": { "progressToken": path } });
        let result = self.request("tools/call", &params, told).await?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            return Err(refused(path, text));
        }
        let answer = serde_json::from_str(text).map_err(|error| strange(path).with_source(error))?;
        answered(path, answer)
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
fn answered(path: &str, mut answer: Value) -> Result<Value, ExitError> {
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
