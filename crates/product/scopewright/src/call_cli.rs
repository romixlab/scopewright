//! `scopewright call` (AI-49): one command of the running app from a shell, its result on the standard output.
//!
//! It goes the way `scopewright mcp` goes: the same socket and bridge, the same tools, the same gate. To the app it is an
//! agent that makes one call and leaves. The JSON alone goes to the standard output; every other word goes to the standard
//! error.

mod apps;
mod args;
mod input;
mod texts;

pub use args::{CallArgs, HELP};

use crate::agent::{Agent, answered};
use crate::told::Told;
use core::time::Duration;
use serde_json::{Map, Value};
use std::io::{IsTerminal as _, Write};
use std::process::ExitCode;
use vc_ui::{Exit, ExitError, Paint};

/// What the command is called in the Agents panel and on the Who track.
const NAME: &str = "scopewright call";

/// The exit of a call that `--timeout` ended.
const TIMEOUT: Exit = Exit::category(4, "timeout");

/// What is asked of the app.
#[derive(Debug, PartialEq)]
enum Asked<'a> {
    /// The commands whose path or help holds this text; all without one.
    List(Option<&'a str>),
    /// What the command takes and gives.
    Help(&'a str),
    /// The call of a command: what the tool `execute` takes.
    Call(&'a str, Map<String, Value>),
}

/// Runs `scopewright call`: writes the result to `out`, and to `err` what else there is to say.
pub fn run(args: &CallArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<ExitCode, ExitError> {
    // before the connection: a mistake in the arguments costs the app nothing
    let asked = Asked::of(args)?;
    let told = Told::new(err);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Exit::FAILURE.error("the call did not start").with_source(error))?;
    let text = runtime.block_on(async {
        let asking = answer(&asked, args.app.as_deref(), &told);
        let Some(time) = args.timeout else { return asking.await };
        // the end of the connection ends the call in the app too, and takes back what it asked the person
        tokio::time::timeout(Duration::from(time), asking).await.unwrap_or_else(|_late| Err(late(&asked)))
    })?;
    writeln!(out, "{text}")
        .and_then(|()| out.flush())
        .map_err(|error| Exit::FAILURE.error("the output could not be written").with_source(error))?;
    Ok(ExitCode::SUCCESS)
}

impl<'a> Asked<'a> {
    /// What `args` ask for. It reads the standard input or a file where they name it.
    fn of(args: &'a CallArgs) -> Result<Self, ExitError> {
        if let Some(filter) = &args.list {
            return Ok(Self::List(filter.as_deref()));
        }
        let named = args.help.as_ref().and_then(Option::as_deref);
        let Some(path) = named.or(args.command.as_deref()) else {
            return Err(Exit::BAD_ARGS.error("give a COMMAND, or --list to see them"));
        };
        if args.help.is_some() {
            return Ok(Self::Help(path));
        }
        let mut call = Map::new();
        call.insert("path".to_owned(), path.into());
        if let Some(text) = &args.arguments {
            call.insert("args".to_owned(), Value::Object(input::object(text)?));
        }
        if let Some(text) = &args.value {
            call.insert("value".to_owned(), input::value(text)?);
        }
        if let Some(project) = args.project {
            call.insert("project".to_owned(), project.into());
        }
        input::fits(&call)?;
        Ok(Self::Call(path, call))
    }
}

/// What the app answers to `asked`, as it is printed.
async fn answer(asked: &Asked<'_>, app: Option<&str>, told: &Told<'_>) -> Result<String, ExitError> {
    let window = apps::chosen(app, told).await?;
    let mut agent = Agent::connect_as_mcp(NAME, window, told).await?;
    match asked {
        Asked::List(filter) => texts::list(&mut agent, *filter, told).await,
        Asked::Help(path) => {
            let about = Map::from_iter([("path".to_owned(), Value::from(*path))]);
            let reply = agent.tool("describe", (path, about), told).await?;
            Ok(texts::help(&reply.json, Paint::stdout()))
        }
        Asked::Call(path, call) => {
            let reply = agent.tool("execute", (path, call.clone()), told).await?;
            let mut value = answered(path, reply.json)?;
            if let Some(picture) = reply.picture {
                texts::put_picture(&mut value, picture);
            }
            Ok(texts::json(&value, std::io::stdout().is_terminal()))
        }
    }
}

/// The error when the time of `asked` is up.
fn late(asked: &Asked<'_>) -> ExitError {
    TIMEOUT.error(match asked {
        Asked::Call(path, _) => {
            format!("no answer to {path} in the time of --timeout: a question to the person is taken back, but what already ran stays done")
        }
        Asked::List(_) | Asked::Help(_) => "the app did not answer in the time of --timeout".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{Asked, CallArgs};
    use serde_json::json;

    fn args(command: &str) -> CallArgs {
        CallArgs { command: Some(command.to_owned()), ..CallArgs::default() }
    }

    #[test]
    fn a_call_holds_only_what_was_given() {
        let bare = args("session.list");
        let Ok(Asked::Call("session.list", call)) = Asked::of(&bare) else {
            panic!("a call")
        };
        assert_eq!(serde_json::Value::Object(call), json!({ "path": "session.list" }));
        let full = CallArgs {
            arguments: Some(r#"{"path":"tone.wav"}"#.to_owned()),
            project: Some(3),
            ..args("session.tapes.open_file")
        };
        let Ok(Asked::Call(_, call)) = Asked::of(&full) else {
            panic!("a call")
        };
        let sent = json!({ "path": "session.tapes.open_file", "args": { "path": "tone.wav" }, "project": 3 });
        assert_eq!(serde_json::Value::Object(call), sent);
    }

    #[test]
    fn help_is_of_the_command_before_or_after_it() {
        let after = CallArgs { help: Some(Some("a.b".to_owned())), ..CallArgs::default() };
        let before = CallArgs { help: Some(None), ..args("a.b") };
        for args in [after, before] {
            assert_eq!(Asked::of(&args).expect("help"), Asked::Help("a.b"));
            assert!(!args.asks_own_help());
        }
        assert!(CallArgs { help: Some(None), ..CallArgs::default() }.asks_own_help());
    }
}
