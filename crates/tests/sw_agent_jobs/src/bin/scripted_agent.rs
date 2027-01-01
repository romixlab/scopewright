//! An agent without a model, for the test of the counter: it does the job `error-link` with the worked calls of the topic that the
//! start text names for links.
//!
//! It takes the arguments of `claude` and writes a log as `claude` does. It knows no command and no topic by itself: one that it
//! is not told, or told wrongly, is not asked for or is refused, as with a model that trusts what it reads.
//!
//! As the model `waits` it writes a file of that name into its folder and does nothing more, for the test that stops it.

use serde_json::{Value, json};
use std::io::{BufRead as _, BufReader, Error, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};

/// The exit code of a call with wrong arguments, as clap gives it.
const WRONG_CALL: u8 = 2;

fn main() -> ExitCode {
    let is_waiting = argument("--model").is_ok_and(|model| model == "waits");
    let done = if is_waiting {
        wait()
    } else {
        match argument("--mcp-config") {
            Ok(config) => work(&config),
            Err(error) => return failed(&error, ExitCode::from(WRONG_CALL)),
        }
    };
    done.map_or_else(|error| failed(&error, ExitCode::FAILURE), |()| ExitCode::SUCCESS)
}

/// Prints `error` and gives `code`.
fn failed(error: &Error, code: ExitCode) -> ExitCode {
    // nothing hears of a closed terminal
    let _printed = writeln!(std::io::stderr(), "scripted_agent: {error}");
    code
}

/// The value after the argument `name`.
fn argument(name: &str) -> Result<String, Error> {
    let after = std::env::args().skip_while(|one| one != name).nth(1);
    after.ok_or_else(|| Error::other(format!("no {name}")))
}

/// Does nothing until it is stopped; the file says that it is there.
fn wait() -> Result<(), Error> {
    std::fs::write("waits", "")?;
    loop {
        std::thread::park();
    }
}

/// Does the job with the server that `config` names.
fn work(config: &str) -> Result<(), Error> {
    let servers: Value = serde_json::from_str(config)?;
    let mut server = Server::start(&servers["mcpServers"]["scopewright"])?;
    log(&json!({ "type": "system", "subtype": "init", "model": "scripted", "mcp_servers": [{ "name": "scopewright" }] }))?;
    let start = begun(&mut server)?;
    let answer = answered(&mut server, &start)?;
    log(&json!({ "type": "result", "subtype": "success", "is_error": false, "result": answer, "usage": { "output_tokens": 1 } }))?;
    server.child.kill()?;
    server.child.wait()?;
    Ok(())
}

/// Greets `server`; its start text.
fn begun(server: &mut Server) -> Result<String, Error> {
    let start = server.ask(
        "initialize",
        &json!({ "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "scripted", "version": "1" } }),
    )?;
    server.tell(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    Ok(start["instructions"].as_str().unwrap_or_default().to_owned())
}

/// What stands before the name of the topic on links in the start text.
const LINK_TOPIC: &str = "gives a link for your answer: topic `";

/// Counts the errors of the log and links the last one, by the calls of the topic that `start` names for links.
fn answered(server: &mut Server, start: &str) -> Result<String, Error> {
    let after = start.split_once(LINK_TOPIC).and_then(|(_, after)| after.split_once('`'));
    let Some((topic, _)) = after else {
        return Ok("I do not know where to read how to link.".to_owned());
    };
    let guide = &server.text(&json!({ "tool": "guide", "arguments": { "topic": topic } }))?;
    let Some(tracks) = shown(guide, |call| call["arguments"]["args"].get("filter").is_some()) else {
        return Ok("I do not know how to list the tracks.".to_owned());
    };
    let told = server.call(&tracks)?;
    let of_log = |track: &&Value| track["source"]["path"] == "console[0].received";
    let Some(track) = told["Ok"]["tracks"].as_array().into_iter().flatten().find(of_log) else {
        return Ok("I found no log.".to_owned());
    };
    let query = json!({ "track": track["track"], "range": { "start": "0 s", "end": "3600 s" },
        "filter": { "types": [], "text": "sensor timeout" }, "limit": 50, "detail": "Line" });
    let page = server.call(&json!({ "tool": "query", "arguments": { "path": "capture.items", "args": { "query": query } } }))?;
    let errors = page["Ok"]["items"].as_array().cloned().unwrap_or_default();
    let count = errors.len();
    let (Some(last), Some(mut link)) = (errors.last(), shown(guide, |call| call["arguments"]["args"].get("target").is_some())) else {
        return Ok(format!("The board reports {count} timeouts. I do not know how to link one."));
    };
    link["arguments"]["args"]["target"] = json!({ "Item": last["lasting"] });
    let linked = server.call(&link)?;
    Ok(format!(
        "The board reports {count} timeouts, the last one is {}.",
        linked["Ok"].as_str().unwrap_or("not linked")
    ))
}

/// The first worked call of `guide` that `is_it`.
fn shown(guide: &str, is_it: impl Fn(&Value) -> bool) -> Option<Value> {
    let blocks = guide.split("```json\n").skip(1).filter_map(|block| block.split("```").next());
    blocks.filter_map(|block| serde_json::from_str(block).ok()).find(is_it)
}

/// Writes `message` as a line of the log.
fn log(message: &Value) -> Result<(), Error> {
    writeln!(std::io::stdout(), "{message}")
}

/// The MCP server, as a program an agent starts.
struct Server {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    asked: u64,
}

impl Server {
    fn start(config: &Value) -> Result<Self, Error> {
        let args = config["args"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let program = config["command"].as_str().ok_or_else(|| Error::other("no server"))?;
        let mut child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let to = child.stdin.take().ok_or_else(|| Error::other("no stdin"))?;
        let from = child.stdout.take().ok_or_else(|| Error::other("no stdout"))?;
        Ok(Self { child, to, from: BufReader::new(from), asked: 0 })
    }

    fn tell(&mut self, message: &Value) -> Result<(), Error> {
        writeln!(self.to, "{message}")?;
        self.to.flush()
    }

    /// The result of the request `method`.
    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, Error> {
        self.asked += 1;
        let id = self.asked;
        self.tell(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.from.read_line(&mut line)? == 0 {
                return Err(Error::other("the server closed"));
            }
            let mut message: Value = serde_json::from_str(&line)?;
            if message["id"] == id {
                return Ok(message["result"].take());
            }
        }
    }

    /// Makes the worked call `call` and gives the JSON of its result; `null` for a refusal.
    fn call(&mut self, call: &Value) -> Result<Value, Error> {
        Ok(serde_json::from_str(&self.text(call)?).unwrap_or(Value::Null))
    }

    /// Makes the worked call `call`, logs it with its result, and gives the text of that.
    fn text(&mut self, call: &Value) -> Result<String, Error> {
        let result = self.ask("tools/call", &json!({ "name": call["tool"], "arguments": call["arguments"] }))?;
        let name = format!("mcp__scopewright__{}", call["tool"].as_str().unwrap_or_default());
        log(
            &json!({ "type": "assistant", "message": { "id": self.asked.to_string(), "content": [{ "type": "tool_use", "name": name }] } }),
        )?;
        let block = json!({ "type": "tool_result", "content": result["content"], "is_error": result["isError"] });
        log(&json!({ "type": "user", "message": { "content": [block] } }))?;
        Ok(result["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    }
}
