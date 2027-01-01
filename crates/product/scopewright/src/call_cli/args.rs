//! What `scopewright call` takes on the command line, and its help.

use crate::export_cli::{numbers, windows};
use crate::script_cli::time;
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter, CompletionCandidate};
use std::ffi::OsStr;
use sw_guide::Commands;
use vc_complete::filtered;

/// What `scopewright call --help` says after its options.
pub const HELP: &str = "The app must be running. The call goes to it as one of an agent: it shows in the Agents
panel and on the Who track, and the policy decides whether it runs, waits for your
approval there or is refused. While it waits, standard error says so. Ctrl-C and the
end of --timeout take the question back; what already ran stays done. After that, or
after your no, the app refuses the same command for 10 s or more and says how long.

JSON is an object with the arguments by name: '{\"path\":\"tone.wav\"}', - for standard
input, or @FILE. The app finds a relative path in its own folders, not in the shell's.
The result goes to standard output as JSON, on one line in a pipe: null for a command
without one. The picture of a picture command is base64 of a PNG in `png`. A stream is
not called: follow it with the MCP tools of `scopewright mcp`.

With several apps running, --app says which: the number of a window, the PID of its
process, or the name of a project open in it. In a tile of the app it is that app.
--project is the `id` of `session.list`, as the MCP tools take it.

Exit codes: 0 done, 1 refused or failed, also when no app runs, 2 wrong usage, a file or
an --app that is not there, or several apps and no --app, 4 the time of --timeout is up.

On Windows the program has no console: the result and the errors show only when they
go to a pipe or a file. Quotes are easiest kept in a file:
  cmd /c \"scopewright call session.list 2>&1\" | Out-String
  cmd /c \"scopewright call session.tapes.open_file @open.json > out.json 2> err.txt\"
cmd /c waits for the end and hands standard input on. PowerShell alone may do neither.

Examples:
  scopewright call --list tapes                the commands with \"tapes\" in name or help
  scopewright call --help session.tapes.open_file
                                               what a command takes and gives
  scopewright call session.tapes.open_file '{\"path\":\"tone.wav\",\"spill\":\"Ask\"}'
  scopewright call session.list | jq '.[].name'
  jq -n '{name:\"bench\"}' | scopewright call session.new -
  echo '{\"scale\":\"100 %\"}' | scopewright call picture.window - | jq -r .png | base64 -d > window.png
  scopewright call --app 2 --project 3 --timeout 30s capture.stop";

/// What `call` takes.
#[derive(Debug, Default, PartialEq, Eq, clap::Args)]
pub struct CallArgs {
    /// The command, by its dotted path as --list names it
    #[arg(value_name = "COMMAND", required_unless_present_any = ["list", "help"], add = ArgValueCompleter::new(commands))]
    pub command: Option<String>,
    /// Its arguments as a JSON object; - reads standard input, @FILE a file
    #[arg(value_name = "JSON")]
    pub arguments: Option<String>,
    /// Write JSON to the property COMMAND; - reads standard input, @FILE a file
    #[arg(long, value_name = "JSON", allow_hyphen_values = true, conflicts_with = "arguments")]
    pub value: Option<String>,
    /// The open project the call is for, by its number [default: the one in front, or the tile's]
    #[arg(long, value_name = "N", add = ArgValueCompleter::new(numbers))]
    pub project: Option<u32>,
    /// The app to call when several run: a window's number, a PID or the name of an open project
    #[arg(long, value_name = "NAME|PID", add = ArgValueCandidates::new(windows))]
    pub app: Option<String>,
    /// Give up after TIME, as 500ms, 30s or 5min [default: wait for the person]
    #[arg(long, value_name = "TIME", value_parser = time)]
    pub timeout: Option<exact_units::Millis<u64>>,
    /// List the commands with their help, or those with FILTER in path or help
    #[arg(long, value_name = "FILTER", num_args = 0..=1, conflicts_with_all = ["command", "arguments", "value", "project", "help"])]
    #[expect(clippy::option_option, reason = "clap's form of a flag with a value that may be left out")]
    pub list: Option<Option<String>>,
    /// Print this help, or what COMMAND of the running app takes and gives
    #[arg(short = 'h', long, value_name = "COMMAND", num_args = 0..=1, add = ArgValueCompleter::new(commands))]
    #[expect(clippy::option_option, reason = "clap's form of a flag with a value that may be left out")]
    pub help: Option<Option<String>>,
}

impl CallArgs {
    /// Whether the help of `call` itself is asked for, which needs no app.
    pub fn asks_own_help(&self) -> bool {
        self.help == Some(None) && self.command.is_none()
    }
}

/// The commands of this version with the first sentence of their help, for completion: a Tab asks no app. Those of a device
/// are known to the app alone.
fn commands(typed: &OsStr) -> Vec<CompletionCandidate> {
    let is_refused = |path: &str| sw_commands::unbuilt().any(|mark| mark.path == path);
    let all = Commands::of(&sw_commands::api(), is_refused);
    filtered(all.all().iter().map(|command| (command.path.clone(), command.about.clone())), typed)
}
