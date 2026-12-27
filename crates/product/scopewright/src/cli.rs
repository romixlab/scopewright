//! The command line: the window without a subcommand, `mcp` for an agent that starts its MCP server as a program,
//! `config` and `check` for the settings, and `self` and `--self-check` for the install (PLAT-52).

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand, ValueHint};
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter, CompletionCandidate};
use std::ffi::OsString;
use std::path::PathBuf;
use sw_serve::Window;
use ve_basics::BuildInfo;

/// Examples under `--help`.
const EXAMPLES: &str = "Examples:
  scopewright                                          open the window
  scopewright bench.wwt                                open a project, a sound file or a saved bug report
  claude mcp add scopewright -- scopewright mcp        let Claude Code use the running app
  scopewright config show --origin                     the settings and where each value comes from
  scopewright --set mcp.socket=false                   a window that takes no agents this run
  scopewright script test bench.rhai                   try a script on the demo dongle, without a window
  scopewright chart loop.json -o loop.svg              draw a chart, without a window
  scopewright export bench.wwt ADC --format arrow -o adc.arrow
                                                       a track as a file of other programs
  scopewright --data /tmp/try                          a window with a data folder of its own
  scopewright self releases                            the kept releases of this install
  source <(COMPLETE=bash scopewright)                  complete commands and windows in bash (also zsh, fish)";

/// What `scopewright mcp --help` says after its options.
const MCP_HELP: &str = "The app must be running. Each agent shows in its Agents panel. A command the policy
does not allow outright waits there for your approval. The connection ends when the
agent closes stdin. Without an agent at stdin it ends with an error.

On Windows from another PC, start it through cmd, which waits for it and hands stdin on:
  ssh pc \"cmd /c scopewright mcp\"
PowerShell may do neither.

An agent that a tile started on another PC finds the app by SCOPEWRIGHT_ADDRESS and
SCOPEWRIGHT_TILE, which the tile set there. It proves the token to the app
(SCOPEWRIGHT-PROOF) and never sends it.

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

/// What `scopewright script --help` says after its options.
const SCRIPT_HELP: &str = "FILE is a script's text; - reads standard input. What the script prints goes to standard
output, everything else to standard error. With --json, standard output has one object
per event.

Exit codes: 0 done, 1 the script failed, 2 wrong usage or an error the check found,
130 stopped with Ctrl-C. The first Ctrl-C lets on_end run, the second ends at once.

Examples:
  scopewright script check bench.rhai              its errors, and the commands it will call
  scopewright script test bench.rhai --time 30s    run it on the demo dongle, 30 s at most
  scopewright script test - --json < bench.rhai    from standard input, one object per event";

/// What `scopewright chart --help` says after its options.
const CHART_HELP: &str = "FILE is the description of a chart as JSON; - reads standard input. The files it names lie
beside it. What was read from the numbers goes to standard output, with what was
assumed; the running app is not needed.

Exit codes: 0 done, 1 the file was not written, 2 wrong usage or a description that
makes no chart.

Examples:
  scopewright chart --about                    the kinds of charts
  scopewright chart --about bode               the fields of one, and an example
  scopewright chart loop.json                  only what is read from it
  scopewright chart loop.json -o loop.pdf      as SVG, PDF or PNG, by the extension";

/// What `scopewright export --help` says after its options.
const EXPORT_HELP: &str = "FILE is a project's file: it is opened to read only, and the app is not needed. With
--project, NAME is a project open in the running app, which shows the command in its
Agents panel and may ask you there before it writes.

TRACK is the name on the track's lane; without it the command lists the names. What the
lane shows is written, of every run: not what a later run covers. TIME has its unit, as
2.5s or 300ms, and counts from the start of the first run that holds the track. An event
that starts before --from and lasts past it is written too.

The data alone goes to standard output, everything else to standard error. A file at
-o FILE is replaced once the new one is whole. A format that writes a second file puts
it beside the first. The formats of other programs' modules need --project.

Exit codes: 0 done, 1 the export failed, 2 wrong usage, a name that is not there or a
format that does not take the track, 78 a bad setting, 130 stopped with Ctrl-C, which
leaves no file.

Examples:
  scopewright export bench.wwt ADC --format arrow -o adc.arrow
                                 the samples as stored, with scale, runs and gaps
  scopewright export bench.wwt ADC --format csv --from 1s --to 1.5s
                                 half a second as text, to a pipe
  scopewright export --project bench \"CAN 1\" --format arrow -o can.arrow
                                 from the project open in the app";

/// What `scopewright self --help` says after its options.
const SELF_HELP: &str = "An install keeps several releases side by side and starts the current one. The
installer and the updater add releases; these commands do it by hand. Settings,
data and projects stay where they are.

Examples:
  scopewright self releases                 the kept releases, the current one marked
  scopewright self switch 0.27.0-ab12cd3    run that release from the next start
  scopewright self install --local          add this build as a new release, on trial";

/// What the arguments ask for.
#[derive(Debug, Parser)]
#[command(
    name = "scopewright",
    about = env!("CARGO_PKG_DESCRIPTION"),
    after_help = EXAMPLES
)]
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
    /// Keep the window's state, logs and unsaved projects in FOLDER, so a preview build leaves the installed app's alone
    #[arg(long, value_name = "FOLDER", value_hint = ValueHint::DirPath)]
    pub data: Option<PathBuf>,
    /// Check that this release can run here, say which release of which install it is, and exit
    #[arg(long, exclusive = true)]
    pub self_check: bool,
    /// Open FILE in the window: a project (.wwt), a sound file, or a saved bug report (.zip) to look at
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub file: Option<PathBuf>,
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
    /// Refuse what is wrong in the settings files and variables; with a project's FILE, run its checks: 0 when all passed, 1 when not
    #[command(
        after_help = "Examples:\n  scopewright check                                every settings file and variable\n  \
                            scopewright --config bench.toml check            with bench.toml as the project file\n  \
                            scopewright check bench.wwt                      the checks of a project\n  \
                            scopewright check bench.wwt --span 1s..2.5s --report page.html    those in a span, with a page to keep"
    )]
    Check(CheckArgs),
    /// Check a script, or try it on the demo dongle without a window
    #[command(after_help = SCRIPT_HELP)]
    Script {
        #[command(subcommand)]
        command: Script,
    },
    /// Draw a chart from its description as SVG, PDF or PNG, and print what is read from its numbers
    #[command(after_help = CHART_HELP)]
    Chart(ChartArgs),
    /// Write a track of a project as a file of other programs: Arrow, CSV, WAV and more
    #[command(after_help = EXPORT_HELP)]
    Export(ExportArgs),
    /// Install this release, list the kept releases, switch between them, uninstall
    #[command(name = "self", after_help = SELF_HELP)]
    SelfManage {
        #[command(subcommand)]
        command: SelfCommand,
    },
}

/// What `check` takes.
#[derive(Debug, Default, PartialEq, Eq, clap::Args)]
pub struct CheckArgs {
    /// The project whose checks run; left out, the settings are checked
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub project: Option<PathBuf>,
    /// Run only the checks that lie within FROM..TO of the project's time, as 1s..2.5s
    #[arg(long, value_name = "FROM..TO", requires = "project", value_parser = crate::check_cli::span)]
    pub span: Option<crate::check_cli::Span>,
    /// Write one page of HTML with the results to FILE; one that is there is replaced
    #[arg(long, value_name = "FILE", requires = "project", value_hint = ValueHint::FilePath)]
    pub report: Option<PathBuf>,
    /// Print the results as one JSON object
    #[arg(long, requires = "project")]
    pub json: bool,
}

/// What `chart` takes.
#[derive(Debug, PartialEq, Eq, clap::Args)]
pub struct ChartArgs {
    /// The description; - reads standard input
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath, required_unless_present = "about")]
    pub file: Option<PathBuf>,
    /// Draw it to FILE, .svg, .pdf or .png; one that is there is replaced
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub output: Option<PathBuf>,
    /// Print what is read as one JSON object
    #[arg(long)]
    pub json: bool,
    /// List the kinds of charts, or print the fields of KIND with an example
    #[arg(long, value_name = "KIND", num_args = 0..=1, conflicts_with_all = ["file", "output", "json"],
          add = ArgValueCandidates::new(chart_kinds))]
    #[expect(clippy::option_option, reason = "clap's form of a flag with a value that may be left out")]
    pub about: Option<Option<String>>,
}

/// What `export` takes.
#[derive(Debug, PartialEq, Eq, clap::Args)]
pub struct ExportArgs {
    /// The project's file; left out with --project
    #[arg(value_name = "FILE", add = ArgValueCompleter::new(crate::export_cli::files))]
    pub file: Option<OsString>,
    /// The track, by the name on its lane
    #[arg(value_name = "TRACK", add = ArgValueCompleter::new(crate::export_cli::tracks))]
    pub track: Option<String>,
    /// Export from the project NAME that is open in the running app
    #[arg(long, value_name = "NAME", add = ArgValueCompleter::new(crate::export_cli::projects))]
    pub project: Option<String>,
    /// The window that has the project open, by number [default: all that run]
    #[arg(long, value_name = "N", requires = "project", add = ArgValueCandidates::new(windows))]
    pub window: Option<Window>,
    /// The format, as arrow, csv or wav; one of another program as MODULE/FORMAT
    #[arg(long, value_name = "F", add = ArgValueCompleter::new(crate::export_cli::formats))]
    pub format: String,
    /// Leave out what is before TIME
    #[arg(long, value_name = "TIME", value_parser = crate::export_cli::time)]
    pub from: Option<exact_units::Nanos<i64>>,
    /// Leave out what is at TIME and after
    #[arg(long, value_name = "TIME", value_parser = crate::export_cli::time)]
    pub to: Option<exact_units::Nanos<i64>>,
    /// Write to FILE; - is standard output, also the default where that is no terminal
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub output: Option<PathBuf>,
}

/// The kinds of charts, each with the question it answers, for completion.
fn chart_kinds() -> Vec<CompletionCandidate> {
    let candidate = |kind: &sw_charts::Kind| CompletionCandidate::new(kind.name).help(Some(kind.text.into()));
    sw_charts::kinds().iter().map(candidate).collect()
}

/// What `script` does.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Script {
    /// Print what is wrong in a script as FILE:LINE:COLUMN: message, and the commands it will call
    #[command(after_help = "Examples:\n  scopewright script check bench.rhai                  a program\n  \
                            scopewright script check pmbus.rhai --use decoder    a decoder")]
    Check {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
        /// What the script is for
        #[arg(long = "use", value_enum, default_value_t, value_name = "USE")]
        used_as: ScriptUsed,
        /// Print one JSON object per finding and command
        #[arg(long)]
        json: bool,
    },
    /// Run a script against the demo dongle, pw0, in a session of its own: no real device, no file
    #[command(after_help = "Examples:\n  scopewright script test bench.rhai               until it ends\n  \
                            scopewright script test bench.rhai --time 30s    30 s at most; that is no failure")]
    Test {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
        /// What the script is for; only a program runs so far
        #[arg(long = "use", value_enum, default_value_t, value_name = "USE")]
        used_as: ScriptUsed,
        /// The recording an analysis or a decoder runs on; not there yet
        #[arg(long, value_name = "FILE.csv", value_hint = ValueHint::FilePath)]
        input: Option<PathBuf>,
        /// Stop it after TIME, such as 500ms, 30s, 5min or 2h; its on_end still runs
        #[arg(long, value_name = "TIME", value_parser = crate::script_cli::time)]
        time: Option<exact_units::Millis<u64>>,
        /// Print one JSON object per event
        #[arg(long)]
        json: bool,
    },
    /// Run a script in the open window; not there yet, `test` runs it on the demo dongle
    #[command(after_help = "Examples:\n  scopewright script run bench.rhai")]
    Run {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
    },
}

/// What a script is for, as `--use` takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum ScriptUsed {
    /// It drives devices and the session
    #[default]
    Program,
    /// It makes tracks from tracks
    Analysis,
    /// It decodes the bytes of a bus
    Decoder,
}

impl From<ScriptUsed> for sw_script_api::ScriptUse {
    fn from(used_as: ScriptUsed) -> Self {
        match used_as {
            ScriptUsed::Program => Self::Program,
            ScriptUsed::Analysis => Self::Analysis,
            ScriptUsed::Decoder => Self::Decoder,
        }
    }
}

/// What `self` does.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum SelfCommand {
    /// Add the release folder this program runs from to the install and make it the current release
    #[command(
        after_help = "The installer and install.sh run it from the unpacked release. An installed release counts as good \
                      at once; a --local one runs on trial until its window has come up.\n\n\
                      Examples:\n  scopewright self install            the release as published\n  \
                      scopewright self install --local    a build of this PC, as VERSION-COMMIT-localN"
    )]
    Install {
        /// Add it as a new local build, VERSION-COMMIT-localN, on trial
        #[arg(long)]
        local: bool,
        #[command(flatten)]
        root: Root,
    },
    /// List the kept releases: id, version, where it came from, current, good, on trial, failed
    #[command(after_help = "Examples:\n  scopewright self releases")]
    Releases {
        #[command(flatten)]
        root: Root,
    },
    /// Make a kept release the current one; it runs from the next start, on trial unless it is the good one
    #[command(after_help = "Examples:\n  scopewright self switch 0.27.0-ab12cd3    back to an earlier release")]
    Switch {
        /// The release's id, as `scopewright self releases` lists it
        id: String,
        #[command(flatten)]
        root: Root,
    },
    /// Remove the install: the launcher on PATH, the menu entry, the icon and every kept release
    #[cfg(target_os = "linux")]
    #[command(
        after_help = "Settings, logs and projects stay where they are. On Windows, Settings > Apps uninstalls.\n\n\
                      Examples:\n  scopewright self uninstall"
    )]
    Uninstall,
}

/// Where the install is: on Windows `--root` or `%LOCALAPPDATA%\Programs\Scopewright`, on Linux always
/// `~/.local/lib/scopewright` with the launcher in `~/.local/bin`.
#[derive(Debug, Default, PartialEq, Eq, clap::Args)]
pub struct Root {
    /// The install folder [default: %LOCALAPPDATA%\Programs\Scopewright]
    #[cfg(windows)]
    #[arg(long, value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub root: Option<PathBuf>,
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
    use super::{Cli, Command, SelfCommand};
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
        for flag in ["--version", "-V", "--help", "-h", "--self-check"] {
            assert!(cli.contains(&flag), "the launcher would start `scopewright {flag}` as the window");
        }
    }

    #[test]
    fn the_self_check_stands_alone() {
        let cli = Cli::try_parse_from(["scopewright", "--self-check"]).expect("it parses");
        assert!(cli.self_check && cli.command.is_none(), "{cli:?}");
        let error = Cli::try_parse_from(["scopewright", "--self-check", "--set", "a=b"]).expect_err("refused");
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict, "{error}");
    }

    #[test]
    fn self_switch_takes_a_release() {
        let cli = Cli::try_parse_from(["scopewright", "self", "switch", "0.27.0-ab12cd3"]).expect("it parses");
        let Some(Command::SelfManage { command: SelfCommand::Switch { id, .. } }) = cli.command else {
            panic!("not a switch: {cli:?}");
        };
        assert_eq!(id, "0.27.0-ab12cd3");
    }

    #[test]
    fn without_a_subcommand_the_window_opens() {
        assert_eq!(Cli::try_parse_from(["scopewright"]).expect("it parses").command, None);
    }

    #[test]
    fn the_help_of_mcp_says_that_the_bridge_proves_the_token() {
        let mut command = Cli::command();
        let help = command.find_subcommand_mut("mcp").expect("it is there").render_long_help().to_string();
        assert!(help.contains(sw_agent::PROOF_WORD), "a start on another PC looks for it: {help}");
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
    fn an_export_takes_a_file_or_an_open_project() {
        let export = |line: &[&str]| {
            let line = ["scopewright", "export", "--format", "csv"].iter().chain(line);
            Cli::try_parse_from(line).map(|cli| match cli.command {
                Some(Command::Export(args)) => args,
                other => panic!("not an export: {other:?}"),
            })
        };
        let args = export(&["bench.wwt", "ADC", "--from", "2.5 ms"]).expect("it parses");
        assert_eq!((args.track.as_deref(), args.from), (Some("ADC"), Some(exact_units::Nanos::new(2_500_000))));
        let args = export(&["--project", "bench", "ADC", "--window", "2"]).expect("it parses");
        assert_eq!((args.project.as_deref(), args.window), (Some("bench"), Window::new(2)));
        assert!(export(&["bench.wwt", "ADC", "--window", "2"]).is_err(), "a file is in no window");
        assert!(export(&["bench.wwt", "ADC", "--to", "2"]).is_err(), "a time has its unit");
        assert!(Cli::try_parse_from(["scopewright", "export", "bench.wwt", "ADC"]).is_err(), "a format is given");
    }

    #[test]
    fn a_check_is_of_the_settings_or_of_a_project() {
        let check = |line: &[&str]| {
            let line = ["scopewright", "check"].iter().chain(line);
            Cli::try_parse_from(line).map(|cli| match cli.command {
                Some(Command::Check(args)) => args,
                other => panic!("not a check: {other:?}"),
            })
        };
        assert_eq!(check(&[]).expect("it parses"), super::CheckArgs::default());
        let args = check(&["bench.wwt", "--span", "1s..", "--json"]).expect("it parses");
        let from = args.span.map(|span| (span.from, span.to));
        assert_eq!((from, args.json), (Some((Some(exact_units::Nanos::new(1_000_000_000)), None)), true));
        assert!(check(&["bench.wwt", "--span", "2s..1s"]).is_err(), "it ends before it starts");
        assert!(check(&["--json"]).is_err(), "the settings have no JSON");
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
            "mcp.greet",
            "mcp.remote_port",
            "agents.read_anywhere",
            "agents.write_anywhere",
            "agents.data_asks",
            "scripts.confirm",
            "scripts.at_end",
            "bursts.presets",
            "session.new_tape_offer_bytes",
            "session.import_spill_bytes",
            "session.spill_bytes",
            "session.spill_idle",
            "session.memory_max",
            "session.memory_full",
            "session.memory_warn",
            "session.added_max",
            "session.open_max",
            "session.untitled_keep_days",
            "session.fold_from",
            "session.threads",
            "session.adc_read_every_ms",
            "calls.calls_max",
            "calls.follows_max",
            "calls.follow_queue_max",
            "calls.slow_after",
            "calls.poll_slow",
            "calls.tries_max",
            "calls.retry_wait",
            "calls.retry_wait_max",
            "calls.slow_frame",
            "projects.similar_opens",
            "analysis.spectrogram.save",
            "analysis.spectrogram.added",
            "analysis.bursts.save",
            "analysis.bursts.added",
            "analysis.rate.save",
            "analysis.rate.added",
            "analysis.filter.save",
            "analysis.filter.added",
            "analysis.heat_map.save",
            "analysis.heat_map.added",
            "analysis.operator.save",
            "analysis.operator.added",
            "analysis.script.save",
            "analysis.script.added",
            "updates.mode",
            "updates.channel",
            "updates.check_interval_hours",
            "updates.keep_releases",
            "updates.download_max",
            "updates.start_delay",
            "updates.connect_timeout",
            "updates.manifest_timeout",
            "updates.stall_timeout",
            "start.page",
            "start.demo_loop",
            "start.script_tour",
            "timeline.spectrogram_levels",
            "timeline.fold_lanes",
            "timeline.folded_height",
            "timeline.spotlight",
            "timeline.spotlight_animation",
            "timeline.torch_width",
            "timeline.card_update",
            "timeline.xy_samples_max",
            "timeline.marker_key",
            "exports.groups",
            "exports.answer_max",
            "record.default_rate",
            "record.level_from",
            "record.level_to",
            "record.level_window",
            "record.level_hold",
            "data.ask_above",
            "data.keep_free",
            "data.paths_max",
            "undo.step_over",
            "live.memory",
            "video.frame_rate",
            "video.pointer",
            "video.sound",
            "video.card",
        ];
        let sections = [
            "mcp",
            "agents",
            "scripts",
            "bursts",
            "session",
            "calls",
            "projects",
            "analysis.spectrogram",
            "analysis.bursts",
            "analysis.rate",
            "analysis.filter",
            "analysis.heat_map",
            "analysis.operator",
            "analysis.script",
            "updates",
            "start",
            "timeline",
            "exports",
            "record",
            "data",
            "undo",
            "live",
            "video",
        ];
        assert_eq!(shown, [&sections[..], &keys].concat());
        let set: Vec<String> = super::set_keys().iter().map(|c| c.get_value().to_string_lossy().into_owned()).collect();
        assert_eq!(set[0], "mcp.socket=");
    }
}
