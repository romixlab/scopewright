//! The command line: the window without a subcommand, and `mcp` for an agent that starts its MCP server as a program.

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};
use sw_serve::Window;
use ve_basics::BuildInfo;

/// Examples under `--help`.
const EXAMPLES: &str = "Examples:
  scopewright                                          open the window
  claude mcp add scopewright -- scopewright mcp        let Claude Code use the running app
  source <(COMPLETE=bash scopewright)                  complete commands and windows in bash (also zsh, fish)";

/// What `scopewright mcp --help` says after its options.
const MCP_HELP: &str = "The app must be running. Each agent shows in its Agents panel. A command the policy
does not allow outright waits there for your approval. The connection ends when the
agent closes stdin.

Examples:
  scopewright mcp                  the lowest-numbered window that runs
  scopewright mcp --window 2       the second window";

/// What the arguments ask for.
#[derive(Debug, Parser)]
#[command(name = "scopewright", about = env!("CARGO_PKG_DESCRIPTION"), after_help = EXAMPLES)]
pub struct Cli {
    /// When the output is coloured.
    #[command(flatten)]
    pub color: vc_ui::ColorFlag,
    /// What to do instead of opening the window.
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Connect an agent to the running app: MCP on stdin and stdout
    #[command(after_help = MCP_HELP)]
    Mcp {
        /// The window to connect to, by number [default: the lowest-numbered that runs]
        #[arg(long, value_name = "N", add = ArgValueCandidates::new(windows))]
        window: Option<Window>,
    },
}

/// The command line as given. Answers the shell's completion, `--help`, `--version` and a mistake itself, and exits.
pub fn parse(build: &BuildInfo) -> Cli {
    vc_complete::complete(Cli::command);
    let version = format!("{} ({}, commit {})", build.version, build.git_sha, build.build_time);
    let matches = Cli::command().version(version).get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    cli.color.apply();
    cli
}

/// The windows that run, for the completion of `--window`.
fn windows() -> Vec<CompletionCandidate> {
    let running = sw_serve::socket_dir().map(|dir| sw_serve::running(&dir)).unwrap_or_default();
    running
        .into_iter()
        .map(|window| vc_complete::cand(window.to_string(), "a running window"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command};
    use clap::{CommandFactory as _, Parser as _};
    use sw_serve::Window;

    #[test]
    fn the_command_line_is_sound() {
        Cli::command().debug_assert();
    }

    #[test]
    fn without_a_subcommand_the_window_opens() {
        assert_eq!(Cli::try_parse_from(["scopewright"]).expect("it parses").command, None);
    }

    #[test]
    fn mcp_takes_a_windows_number() {
        let command = |line: &[&str]| Cli::try_parse_from(line).map(|cli| cli.command);
        let mcp = |window| Some(Command::Mcp { window });
        assert_eq!(command(&["scopewright", "mcp"]).expect("it parses"), mcp(None));
        assert_eq!(command(&["scopewright", "mcp", "--window", "2"]).expect("it parses"), mcp(Window::new(2)));
        let error = command(&["scopewright", "mcp", "--window", "9"]).expect_err("no such window");
        assert!(error.to_string().contains("a window's number is 1 to 8"), "{error}");
    }
}
