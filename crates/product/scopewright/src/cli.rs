//! The command line: the window without a subcommand, `mcp` for an agent that starts its MCP server as a program,
//! and `config` and `check` for the settings.

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand, ValueHint};
use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};
use std::path::PathBuf;
use sw_serve::Window;
use ve_basics::BuildInfo;

/// Examples under `--help`.
const EXAMPLES: &str = "Examples:
  scopewright                                          open the window
  claude mcp add scopewright -- scopewright mcp        let Claude Code use the running app
  scopewright config show --origin                     the settings and where each value comes from
  scopewright --set mcp.socket=false                   a window that takes no agents this run
  source <(COMPLETE=bash scopewright)                  complete commands and windows in bash (also zsh, fish)";

/// What `scopewright mcp --help` says after its options.
const MCP_HELP: &str = "The app must be running. Each agent shows in its Agents panel. A command the policy
does not allow outright waits there for your approval. The connection ends when the
agent closes stdin.

Examples:
  scopewright mcp                  the lowest-numbered window that runs
  scopewright mcp --window 2       the second window";

/// What `scopewright config --help` says after its options.
const CONFIG_HELP: &str = "Settings come in layers, the later over the earlier: the defaults, /etc/scopewright/
scopewright.toml, ~/.config/scopewright/scopewright.toml, the nearest scopewright.toml
in this folder or above it (or --config FILE), the SCOPEWRIGHT_* variables, then --set.

Examples:
  scopewright config show --origin         every setting and where it came from
  scopewright config show mcp --json       the MCP settings as JSON
  scopewright check                        refuse what a file has wrong";

/// What the arguments ask for.
#[derive(Debug, Parser)]
#[command(name = "scopewright", about = env!("CARGO_PKG_DESCRIPTION"), after_help = EXAMPLES)]
pub struct Cli {
    /// When the output is coloured.
    #[command(flatten)]
    pub color: vc_ui::ColorFlag,
    /// Read FILE in place of the project's scopewright.toml, the nearest in this folder or above it
    #[arg(long, global = true, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub config: Option<PathBuf>,
    /// Set the setting KEY to VALUE for this run, over the files and variables; read as its variable is
    #[arg(long, global = true, value_name = "KEY=VALUE", value_parser = key_value, add = ArgValueCandidates::new(set_keys))]
    pub set: Vec<(String, String)>,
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
    /// Show the settings in use and where each value came from
    #[command(after_help = CONFIG_HELP)]
    Config {
        #[command(subcommand)]
        command: Config,
    },
    /// Refuse unknown keys, bad values and unreadable files in every settings file and variable
    #[command(
        after_help = "Examples:\n  scopewright check                                every file and variable\n  \
                            scopewright --config bench.toml check            with bench.toml as the project file"
    )]
    Check,
}

/// What `config` shows.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Config {
    /// Print the settings in use, as TOML
    #[command(
        after_help = "Examples:\n  scopewright config show --origin         every setting and where it came from\n  \
                            scopewright config show mcp.socket       one setting\n  \
                            scopewright config show mcp --json       the MCP settings as JSON"
    )]
    Show {
        /// Only this setting or section
        #[arg(add = ArgValueCandidates::new(setting_keys))]
        key: Option<String>,
        /// Say where each value came from
        #[arg(long)]
        origin: bool,
        /// Print JSON, always with the origins
        #[arg(long)]
        json: bool,
    },
    /// Print the JSON Schema of the settings: types, limits, doc lines and defaults
    #[command(after_help = "Examples:\n  scopewright config schema > scopewright.schema.json   for an editor that checks the file")]
    Schema,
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

/// `KEY=VALUE` of `--set`, split at the first `=`; the value is read with the other layers.
fn key_value(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_owned(), value.to_owned())),
        _ => Err(format!("`{text}` is no KEY=VALUE: `scopewright config show` lists the keys")),
    }
}

/// The settings with their doc lines.
fn keys() -> Vec<vc_settings::Key> {
    sw_settings::tool(env!("CARGO_PKG_VERSION")).keys()
}

/// `KEY=` of every setting, for the completion of `--set`.
fn set_keys() -> Vec<CompletionCandidate> {
    keys().into_iter().map(|k| vc_complete::cand(format!("{}=", k.key), k.doc)).collect()
}

/// Every setting and section, for the completion of `config show KEY`.
fn setting_keys() -> Vec<CompletionCandidate> {
    let keys = keys();
    let mut sections: Vec<String> = Vec::new();
    for key in &keys {
        let mut parts: Vec<&str> = key.key.split('.').collect();
        parts.pop();
        let section = parts.join(".");
        if !section.is_empty() && !sections.contains(&section) {
            sections.push(section);
        }
    }
    let sections = sections.into_iter().map(|s| vc_complete::cand(s, "a section of settings"));
    sections.chain(keys.into_iter().map(|k| vc_complete::cand(k.key, k.doc))).collect()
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
    fn the_launcher_starts_every_subcommand_on_the_console() {
        let cli = sw_launch::LAUNCHER.cli;
        let command = Cli::command();
        let subcommands = command.get_subcommands().map(|s| s.get_name().to_owned()).chain(["help".to_owned()]);
        for name in subcommands {
            assert!(cli.contains(&name.as_str()), "the launcher would start `scopewright {name}` as the window");
        }
        for flag in ["--version", "-V", "--help", "-h"] {
            assert!(cli.contains(&flag), "the launcher would start `scopewright {flag}` as the window");
        }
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

    #[test]
    fn set_takes_key_value_pairs_before_or_after_the_command() {
        let cli = Cli::try_parse_from(["scopewright", "check", "--set", "mcp.socket=false", "--set", "a.b=x=y"]);
        let pairs = [("mcp.socket", "false"), ("a.b", "x=y")].map(|(k, v)| (k.to_owned(), v.to_owned()));
        assert_eq!(cli.expect("it parses").set, pairs);
        let before = Cli::try_parse_from(["scopewright", "--set", "mcp.socket=false", "--set", "a.b=x=y", "check"]);
        assert_eq!(before.expect("it parses").set, pairs);
        let error = Cli::try_parse_from(["scopewright", "--set", "mcp.socket"]).expect_err("no value");
        assert!(error.to_string().contains("`mcp.socket` is no KEY=VALUE"), "{error}");
    }

    #[test]
    fn completion_offers_every_setting() {
        let shown: Vec<String> = super::setting_keys().iter().map(|c| c.get_value().to_string_lossy().into_owned()).collect();
        let keys = [
            "mcp.socket",
            "mcp.list_page_max",
            "mcp.batch_max",
            "mcp.reply_max",
            "agents.read_anywhere",
            "agents.write_anywhere",
            "bursts.presets",
            "session.new_tape_offer_bytes",
            "session.import_spill_bytes",
            "session.spill_bytes",
            "session.spill_idle",
            "session.memory_max",
            "session.memory_full",
            "session.memory_warn",
            "session.open_max",
            "session.untitled_keep_days",
            "projects.similar_opens",
            "analysis.spectrogram.save",
            "analysis.spectrogram.added",
            "analysis.bursts.save",
            "analysis.bursts.added",
            "analysis.rate.save",
            "analysis.rate.added",
        ];
        let sections = [
            "mcp",
            "agents",
            "bursts",
            "session",
            "projects",
            "analysis.spectrogram",
            "analysis.bursts",
            "analysis.rate",
        ];
        assert_eq!(shown, [&sections[..], &keys].concat());
        let set: Vec<String> = super::set_keys().iter().map(|c| c.get_value().to_string_lossy().into_owned()).collect();
        assert_eq!(set[0], "mcp.socket=");
    }
}
