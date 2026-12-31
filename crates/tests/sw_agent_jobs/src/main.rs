//! `just agent-jobs`: see the crate's README.

mod cli;

use clap::Parser as _;
use cli::{Cli, Command, Wanted};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use sw_agent_jobs::jobs::{self, Job};
use sw_agent_jobs::table::{self, Made};
use sw_agent_jobs::{Failed, Order, Ran, Stop, judge, relay, run};

/// The file with the table, from the root of the repository.
const TABLE: &str = "features/ai/AI-44-job-runs.md";
/// The time between two lines of the recordings.
const STEP: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ended = match cli.command {
        Some(Command::List) => {
            jobs::all().for_each(|job| say(&format!("{} ({}): {}", job.name, job.kind.name(), job.asks)));
            Ok(())
        }
        Some(Command::Mcp { sockets, start }) => bridged(&sockets, start.as_deref()),
        None => runs(&cli.wanted),
    };
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            say(&format!("sw_agent_jobs: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Prints `line` where a person reads it: the standard output of the bridge belongs to the agent.
fn say(line: &str) {
    // a closed terminal ends nothing here
    let _printed = writeln!(std::io::stderr(), "{line}");
}

/// The agent's way to the bench.
fn bridged(sockets: &Path, start: Option<&Path>) -> Result<(), Failed> {
    let start = start.map(std::fs::read_to_string).transpose().map_err(Failed::at("no start text"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Failed::at("no runtime"))?;
    let ended = runtime.block_on(relay::relay(sockets, start.as_deref(), (tokio::io::stdin(), tokio::io::stdout())));
    // a read of stdin cannot be cancelled: its thread ends with the process
    runtime.shutdown_background();
    ended
}

/// The jobs `wanted` names, how the table calls them, and how often each runs.
fn chosen(wanted: &Wanted) -> Result<(Vec<&'static Job>, &'static str, u32), Failed> {
    if !wanted.only.is_empty() {
        let of_name = |name: &String| jobs::all().find(|job| job.name == *name).ok_or_else(|| Failed::new(format!("no job {name}")));
        return Ok((wanted.only.iter().map(of_name).collect::<Result<_, _>>()?, "chosen", wanted.times.unwrap_or(1)));
    }
    Ok(if wanted.full {
        (jobs::all().collect(), "full", wanted.times.unwrap_or(2))
    } else {
        (jobs::all().filter(|job| job.is_small).collect(), "small", wanted.times.unwrap_or(1))
    })
}

/// Where `program` lies when it is a bare name: an agent outside gets a PATH of its own, in which it would not be found.
fn on_path(program: &Path) -> PathBuf {
    let is_name = program.components().count() == 1;
    let folders = std::env::var_os("PATH").filter(|_path| is_name).unwrap_or_default();
    let found = std::env::split_paths(&folders).map(|folder| folder.join(program)).find(|file| file.is_file());
    found.unwrap_or_else(|| program.to_owned())
}

/// What is `wanted`, with the programs beside this one and the logs in `logs` when no other folder is named.
fn order(wanted: &Wanted, logs: PathBuf) -> Result<Order, Failed> {
    let beside = std::env::current_exe().map_err(Failed::at("this program has no path"))?;
    Ok(Order {
        agent: on_path(&wanted.agent),
        model: wanted.model.clone(),
        start: wanted.start.as_ref().map(std::path::absolute).transpose().map_err(Failed::at("no start text"))?,
        programs: wanted.programs.clone().or_else(|| beside.parent().map(PathBuf::from)).unwrap_or_default(),
        bridge: beside,
        logs: wanted.logs.clone().unwrap_or(logs),
        at_once: wanted.at_once,
        step: STEP,
        stop: Stop::on_signal()?,
    })
}

/// Runs what is `wanted` and writes the table.
fn runs(wanted: &Wanted) -> Result<(), Failed> {
    let (jobs, size, times) = chosen(wanted)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3);
    let root = root.ok_or_else(|| Failed::new("the crate lies in no repository"))?;
    let now = jiff::ZonedDateTime::now();
    let order = order(wanted, root.join("target/agent-jobs").join(now.strftime("%Y-%m-%d-%H%M%S").to_string()))?;
    say(&format!(
        "{} runs; their logs: {}",
        jobs.len() * usize::try_from(times).unwrap_or(1),
        order.logs.display()
    ));
    let mut runs = run(&jobs, times, &order, &say)?;
    if !wanted.unread {
        read(&order, root, &mut runs)?;
    }
    let made = Made {
        day: now.strftime("%-d %b %Y").to_string(),
        version: version(root),
        size: size.to_owned(),
        model: model(&runs),
    };
    let is_kept = size != "chosen" && wanted.start.is_none() && !wanted.unread;
    tell(&made, &runs, &order.logs, is_kept.then(|| root.join(TABLE)).as_deref())
}

/// Shows the table of `runs`, puts it beside their `logs` and, for runs of a whole set, into the file `kept`.
fn tell(made: &Made, runs: &[Ran], logs: &Path, kept: Option<&Path>) -> Result<(), Failed> {
    let told = table::jobs(made, runs);
    std::fs::write(logs.join("table.md"), format!("{}\n{told}", table::line(made, runs))).map_err(Failed::at("no table"))?;
    say(&told);
    if let Some(kept) = kept {
        table::write(kept, made, runs)?;
        say(&format!("written to {}", kept.display()));
    }
    Ok(())
}

/// Has the answers of `runs` read for wrong claims.
fn read(order: &Order, root: &Path, runs: &mut [Ran]) -> Result<(), Failed> {
    say("reading the answers");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Failed::at("no runtime"))?;
    let readings = runtime.block_on(order.stop.or(judge::read(&order.agent, "sonnet", root, runs)))?;
    for (ran, reading) in runs.iter_mut().zip(readings) {
        ran.reading = Some(reading);
    }
    Ok(())
}

/// The model the first log names.
fn model(runs: &[Ran]) -> String {
    let named = runs.first().and_then(|ran| ran.counted.init.as_ref()).and_then(|init| init["model"].as_str());
    named.unwrap_or("unknown").to_owned()
}

/// The version of Scopewright with its commit, such as `0.4.0 (e64b78870)`.
fn version(root: &Path) -> String {
    let asked = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--short=9", "HEAD"])
        .output();
    let commit = asked
        .ok()
        .filter(|asked| asked.status.success())
        .map(|asked| String::from_utf8_lossy(&asked.stdout).trim().to_owned());
    format!("{} ({})", env!("CARGO_PKG_VERSION"), commit.as_deref().unwrap_or("no commit"))
}
