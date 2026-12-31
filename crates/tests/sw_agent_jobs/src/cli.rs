//! The command line.

use clap::{Args, Parser, Subcommand};
use std::num::NonZeroUsize;
use std::path::PathBuf;

/// Runs jobs with an agent on a bench of made-up devices and writes what they took into a table.
///
/// The small run, 6 jobs once, takes about 0.8 million input tokens of the login, the full one, 20 jobs twice, about 8 million.
#[derive(Debug, Parser)]
#[command(name = "sw_agent_jobs", version, args_conflicts_with_subcommands = true)]
pub struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
    #[command(flatten)]
    pub(crate) wanted: Wanted,
}

/// What to run.
#[derive(Debug, Args)]
pub struct Wanted {
    /// All 20 jobs, twice each
    #[arg(long)]
    pub(crate) full: bool,
    /// Only the jobs of these names, once each; nothing goes into the table
    #[arg(long, value_delimiter = ',', conflicts_with = "full")]
    pub(crate) only: Vec<String>,
    /// How often each job runs, in place of what the size says
    #[arg(long)]
    pub(crate) times: Option<u32>,
    /// The model of the agent
    #[arg(long, default_value = "sonnet")]
    pub(crate) model: String,
    /// The agent's program, `claude` or one that takes its arguments
    #[arg(long, default_value = "claude")]
    pub(crate) agent: PathBuf,
    /// A start text to measure in place of the guide's, a Markdown file; nothing goes into the table
    #[arg(long)]
    pub(crate) start: Option<PathBuf>,
    /// How many jobs run at once
    #[arg(long, default_value = "3")]
    pub(crate) at_once: NonZeroUsize,
    /// Does not read the answers for wrong claims; a question then has no result
    #[arg(long)]
    pub(crate) unread: bool,
    /// The folder for the logs [default: a new one in `target/agent-jobs`]
    #[arg(long)]
    pub(crate) logs: Option<PathBuf>,
    /// The folder with `scopewright` and `sw_worker`, for the jobs outside [default: that of this program]
    #[arg(long)]
    pub(crate) programs: Option<PathBuf>,
}

/// What the program does beside running jobs.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Lists the jobs with what they ask
    List,
    /// The agent's way to the bench, over stdin and stdout; the runs start it
    #[command(hide = true)]
    Mcp {
        /// The folder of the bench's socket
        #[arg(long)]
        sockets: PathBuf,
        /// A start text in place of the guide's
        #[arg(long)]
        start: Option<PathBuf>,
    },
}
