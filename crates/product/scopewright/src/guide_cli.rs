//! `scopewright guide` (AI-31): what the app can do and the worked calls for agents, as the tool `guide` gives them, without
//! the running app.

use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};
use std::io::Write;
use sw_guide::{AREAS, Ask, Commands, Door, Guide, TOPICS};
use vc_ui::{Exit, ExitError};

/// What `guide` takes.
#[derive(Debug, Default, PartialEq, Eq, clap::Args)]
pub struct GuideArgs {
    /// Print the worked calls of TOPIC; without it, the areas and the topics
    #[arg(value_name = "TOPIC", conflicts_with_all = ["area", "find"], add = ArgValueCandidates::new(topics))]
    pub topic: Option<String>,
    /// Print all that the app can do in AREA
    #[arg(long, value_name = "AREA", conflicts_with = "find", add = ArgValueCandidates::new(areas))]
    pub area: Option<String>,
    /// Search what the app can do by the words of a job, in English
    #[arg(long, value_name = "WORDS")]
    pub find: Option<String>,
}

/// Runs `scopewright guide`.
pub fn run(args: &GuideArgs, out: &mut dyn Write) -> Result<(), ExitError> {
    let commands;
    let ask = match args {
        GuideArgs { find: Some(job), .. } => {
            commands = Commands::of(&sw_commands::api(), |path| sw_commands::unbuilt().any(|mark| mark.path == path));
            Ask::Find(job, &commands)
        }
        GuideArgs { area: Some(name), .. } => Ask::Area(name),
        GuideArgs { topic: Some(name), .. } => Ask::Topic(name),
        _ => Ask::All,
    };
    let told = Guide::APP.answer(ask, Door::Shell).map_err(|unknown| Exit::BAD_ARGS.error(unknown.to_string()))?;
    writeln!(out, "{}", told.trim_end()).map_err(|error| Exit::FAILURE.error("the output cannot be written").with_source(error))
}

/// The topics, each with what it tells, for completion.
fn topics() -> Vec<CompletionCandidate> {
    let candidate = |topic: &sw_guide::Topic| CompletionCandidate::new(topic.name).help(Some(topic.about.into()));
    TOPICS.iter().map(candidate).collect()
}

/// The areas, each with what it holds, for completion.
fn areas() -> Vec<CompletionCandidate> {
    let candidate = |area: &sw_guide::Area| CompletionCandidate::new(area.name).help(Some(area.about.into()));
    AREAS.iter().map(candidate).collect()
}
