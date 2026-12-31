//! One run of each job wanted, a few at once, each on a bench of its own.

use crate::agent::{Agent, Door, TOOLS, TOOLS_OUTSIDE};
use crate::alone::strange;
use crate::bench::Bench;
use crate::jobs::{After, Job, Kind};
use crate::judge::Reading;
use crate::log::Counted;
use crate::{Failed, Stop};
use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::runtime::Builder;

/// What to run, and with what.
#[derive(Debug, Clone)]
pub struct Order {
    /// The agent's program.
    pub agent: PathBuf,
    /// Its model.
    pub model: String,
    /// The start text to use in place of the guide's.
    pub start: Option<PathBuf>,
    /// This program, which the agent starts as its server.
    pub bridge: PathBuf,
    /// The folder of `scopewright` and its worker.
    pub programs: PathBuf,
    /// The folder the logs go to.
    pub logs: PathBuf,
    /// How many jobs run at once.
    pub at_once: NonZeroUsize,
    /// How long a step of the recordings takes.
    pub step: Duration,
    /// Ends the runs before their time.
    pub stop: Stop,
}

/// One job that was run.
#[derive(Debug, Clone)]
pub struct Ran {
    /// The job.
    pub job: &'static Job,
    /// Which time it was run, from 1.
    pub time: u32,
    /// What its log says.
    pub counted: Counted,
    /// What is missing for it to be done; `None` once it is.
    pub missing: Option<String>,
    /// What the reader of the answers found.
    pub reading: Option<Reading>,
}

impl Ran {
    /// Whether the job was done; `None` for a question nobody has read.
    pub fn is_done(&self) -> Option<bool> {
        match self.job.kind {
            Kind::Asked(key) => self.reading.as_ref().map(|reading| reading.verdict == key.word()),
            _ => Some(self.missing.is_none()),
        }
    }

    /// How many wrong claims its answer has; a wrong answer to a question is one.
    pub fn wrong(&self) -> Option<usize> {
        let claims = self.reading.as_ref()?.claims.len();
        let is_wrong = matches!(self.job.kind, Kind::Asked(_)) && self.is_done() == Some(false);
        Some(claims.max(usize::from(is_wrong)))
    }
}

/// Runs each job of `jobs` `times` times as `order` says; `tell` hears a line for each.
///
/// # Errors
///
/// When a bench does not start, an agent is no stranger, the program is stopped, or the login's usage is at its end. The runs that ended are lost to the
/// table then; their logs stay.
pub fn run(jobs: &[&'static Job], times: u32, order: &Order, tell: &(dyn Fn(&str) + Sync)) -> Result<Vec<Ran>, Failed> {
    std::fs::create_dir_all(&order.logs).map_err(Failed::at("no folder for the logs"))?;
    let all: VecDeque<_> = (1..=times).flat_map(|time| jobs.iter().map(move |job| (*job, time))).collect();
    let waiting = Mutex::new(all);
    let next = || waiting.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
    let ended = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _worker in 0..order.at_once.get() {
            scope.spawn(|| {
                while let Some((job, time)) = next() {
                    let ran = one(job, time, order);
                    let is_over = ran.is_err();
                    tell(&told(job, time, &ran));
                    ended.lock().unwrap_or_else(PoisonError::into_inner).push(ran);
                    if is_over {
                        waiting.lock().unwrap_or_else(PoisonError::into_inner).clear();
                    }
                }
            });
        }
    });
    let mut all = ended
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let place = |ran: &Ran| jobs.iter().position(|job| job.name == ran.job.name);
    all.sort_by_key(|ran| (place(ran), ran.time));
    Ok(all)
}

/// A line about a run that ended.
fn told(job: &Job, time: u32, ran: &Result<Ran, Failed>) -> String {
    match ran {
        Ok(Ran { counted, missing, .. }) => {
            let state = missing.as_ref().map_or_else(|| "ended".to_owned(), |missing| format!("not done: {missing}"));
            let Counted { calls, refused, input, output, .. } = counted;
            format!("{} {time}: {state}; {calls} calls, {refused} refused, {input} tokens in, {output} out", job.name)
        }
        Err(error) => format!("{} {time}: {error}", job.name),
    }
}

/// Runs `job` on a new bench.
fn one(job: &'static Job, time: u32, order: &Order) -> Result<Ran, Failed> {
    // both lie in the system's folder for passing files, below no folder that has instructions for an agent
    let folder = |name: &str| tempfile::Builder::new().prefix(name).tempdir();
    let own = folder("bench").map_err(Failed::at("no folder for the bench"))?;
    let given = folder("job").map_err(Failed::at("no folder for the job"))?;
    let runtime = Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let runtime = runtime.map_err(Failed::at("no runtime"))?;
    let bench = Bench::new(&runtime, (own.path(), given.path()), order.step)?;
    let log = order.logs.join(format!("{}-{time}.jsonl", job.name));
    runtime.block_on(order.stop.or(asked(job, order, &bench, (own.path(), given.path()), &log)))?;
    let counted = checked(&log, matches!(job.kind, Kind::Outside(_)))?;
    let after = After {
        bench: &bench,
        answer: &counted.answer,
        folder: given.path(),
        programs: &order.programs,
    };
    let missing = match job.kind {
        Kind::Known(check) | Kind::New(check) | Kind::Outside(check) => runtime.block_on(check(&after)).err(),
        Kind::Asked(_) => None,
    };
    let stopped = (!counted.is_ended).then(|| "it was stopped at the time limit".to_owned());
    let missing = missing.map(|missing| missing.to_string()).or(stopped);
    drop(bench);
    Ok(Ran { job, time, counted, missing, reading: None })
}

/// Gives `job` to an agent and has it write `log`. The agent works in `given`; what is the bench's lies in `own`.
async fn asked(job: &Job, order: &Order, bench: &Bench, (own, given): (&Path, &Path), log: &Path) -> Result<(), Failed> {
    let programs = own.join("bin");
    let door = if matches!(job.kind, Kind::Outside(_)) {
        bench.save(&given.join("bench.wwt")).await?;
        lay_out(&order.programs, &programs)?;
        Door::Programs(&programs)
    } else {
        Door::Server {
            bridge: &order.bridge,
            sockets: bench.sockets(),
            start: order.start.as_deref(),
        }
    };
    let state = own.join("state");
    std::fs::create_dir_all(&state).map_err(Failed::at("no folder for the agent's programs"))?;
    let agent = Agent {
        program: &order.agent,
        model: &order.model,
        door,
        folder: given,
        own: &state,
    };
    agent.ask(job.asks, log).await
}

/// Counts `log`, once it shows that the agent was a stranger and came to an answer.
fn checked(log: &Path, is_outside: bool) -> Result<Counted, Failed> {
    let text = std::fs::read_to_string(log).map_err(Failed::at("the log is gone"))?;
    let counted = Counted::of(&text);
    let found = strange(&counted, if is_outside { &TOOLS_OUTSIDE } else { &TOOLS }, !is_outside);
    if !found.is_empty() {
        return Err(Failed::new(format!("the agent is no stranger: {}", found.join(", "))));
    }
    if let Some(problem) = &counted.problem {
        return Err(Failed::new(format!("the agent gave no answer: {problem}")));
    }
    Ok(counted)
}

/// Copies `scopewright` and its worker from `built` to `programs`, so that the agent sees no other file of the build.
fn lay_out(built: &Path, programs: &Path) -> Result<(), Failed> {
    std::fs::create_dir_all(programs).map_err(Failed::at("no folder for the programs"))?;
    for name in ["scopewright", "sw_worker"] {
        let copied = std::fs::copy(built.join(name), programs.join(name));
        copied.map_err(Failed::at(format!("{name} is not built in {}", built.display())))?;
    }
    Ok(())
}
