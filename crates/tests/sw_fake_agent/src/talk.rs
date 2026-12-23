//! What the program prints, and the one call it makes.

use serde_json::{Value, json};
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::process::{Command, ExitCode, Stdio};

/// The screen it starts with, as a terminal program prints one: cleared, a box, the prompt.
const SCREEN: &str =
    "\x1b[2J\x1b[H\x1b[1mFake agent\x1b[0m 1.0\r\n\u{256d}\u{2500}\u{2500}\u{256e}\r\n\u{2570}\u{2500}\u{2500}\u{256f}\r\n";

/// Says "working" as a program status (OSC 7501).
const WORKING: &str = "\x1b]7501;state=working\x1b\\";

/// Says "done".
const DONE: &str = "\x1b]7501;state=done\x1b\\";

/// Asks for pastes in brackets, as an agent's prompt does.
const PASTES_ON: &str = "\x1b[?2004h";

/// Asks for them no more, as an agent's menu does.
const PASTES_OFF: &str = "\x1b[?2004l";

/// The program: its first argument picks the server or the agent.
pub fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ended = match args.split_first() {
        Some((first, _)) if first == "mcp" => sw_serve::stdio(None).map_err(io::Error::other).map(|()| ExitCode::SUCCESS),
        Some((first, server)) if first == "--server" => talk(server),
        _ => talk(&[]),
    };
    ended.unwrap_or_else(|error| {
        // Printing is all this program does; a closed terminal ends it anyway.
        let _printed = writeln!(io::stderr(), "sw_fake_agent: {error}");
        ExitCode::FAILURE
    })
}

/// The agent's turn, then the lines typed.
fn talk(server: &[String]) -> io::Result<ExitCode> {
    let mut out = io::stdout();
    write!(out, "{SCREEN}{WORKING}")?;
    out.flush()?;
    if let Some((program, args)) = server.split_first() {
        let me = ask_who(program, args)?;
        write!(out, "I am {me}\r\n")?;
    }
    write!(out, "{DONE}{PASTES_ON}ready\r\n")?;
    out.flush()?;
    repeat(&mut out)
}

/// Says each line typed or pasted again, until `quit CODE` or the end of the input. `menu` asks a question that takes
/// keys alone until the next line.
fn repeat(out: &mut impl io::Write) -> io::Result<ExitCode> {
    for line in io::stdin().lock().lines() {
        let line = line?.replace("\x1b[200~", "").replace("\x1b[201~", "");
        if let Some(code) = line.strip_prefix("quit ") {
            return Ok(code.trim().parse().map_or(ExitCode::FAILURE, |code: u8| ExitCode::from(code)));
        }
        if line == "menu" {
            write!(out, "{PASTES_OFF}pick y or n\r\n")?;
        } else {
            write!(out, "{PASTES_ON}got {line}\r\n")?;
        }
        out.flush()?;
    }
    Ok(ExitCode::SUCCESS)
}

/// Starts the MCP server `program` with this program's environment, as an agent does, and asks it `actors.me`: the text
/// of its answer.
fn ask_who(program: &str, args: &[String]) -> io::Result<String> {
    let mut server = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let closed = || io::Error::other("the server has no pipe");
    let to = server.stdin.take().ok_or_else(closed)?;
    let mut from = BufReader::new(server.stdout.take().ok_or_else(closed)?);
    let result = call_me(to, &mut from)?;
    server.wait()?;
    let text = result.pointer("/content/0/text").and_then(Value::as_str);
    Ok(text.ok_or_else(|| io::Error::other(format!("not a tool's answer: {result}")))?.to_owned())
}

/// Greets the server and calls `actors.me`: the result of the call. The server hears the end as `to` closes.
fn call_me(mut to: impl io::Write, from: &mut impl io::BufRead) -> io::Result<Value> {
    let hello = json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": { "name": "fake-agent", "version": "1.0" },
    });
    writeln!(to, "{}", json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello }))?;
    answer(from, 1)?;
    writeln!(to, "{}", json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    let call = json!({ "name": "query", "arguments": { "path": "actors.me" } });
    writeln!(to, "{}", json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call }))?;
    answer(from, 2)
}

/// The result of request `id`, past the notifications before it.
fn answer(from: &mut impl io::BufRead, id: u64) -> io::Result<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        if from.read_line(&mut line)? == 0 {
            return Err(io::Error::other("the server closed before it answered"));
        }
        let mut message: Value = serde_json::from_str(&line)?;
        if message.get("id").and_then(Value::as_u64) == Some(id) {
            return match message.get_mut("result") {
                Some(result) => Ok(result.take()),
                None => Err(io::Error::other(format!("refused: {message}"))),
            };
        }
    }
}
