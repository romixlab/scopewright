//! What a lane's menu offers of the programs on this PC: Analyse, an entry per decoder and analysis of each, and on a lane
//! a program made its own entries.

use crate::analysis::runs_over;
use crate::offer::{ANALYSE, Offer, remove};
use crate::program::ProgramSource;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Store;

/// The id of a program lane's Compute entry.
pub const COMPUTE: &str = "program.compute";
/// The id of a program lane's Remove entry.
pub const REMOVE: &str = "program.remove";
/// What begins the id of the Analyse entry of a program; the ids of the program and of its decoder follow.
const PROGRAM_PREFIX: &str = "analyse.program.";
/// Longest id of an entry written out, in bytes: the ids of the entries over a span put the track before it.
const ID_MAX: usize = 64;
/// Most letters of a program's own words on hover, so that what the app says of it fits too.
const ABOUT_MAX: usize = 120;

/// The id of the Analyse entry of `source`: its ids, or a hash of them where they are long.
fn entry_id(source: &ProgramSource) -> String {
    entry_id_of(&source.program, &source.pipeline)
}

/// The id of the Analyse entry of the decoder or analysis `pipeline` of `program`.
#[must_use]
pub fn entry_id_of(program: &str, pipeline: &str) -> String {
    let id = format!("{PROGRAM_PREFIX}{program}/{pipeline}");
    if id.len() <= ID_MAX {
        return id;
    }
    // FNV-1a: the same in every version
    let hash = id
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{PROGRAM_PREFIX}{hash:016x}")
}

/// The one of `programs` an Analyse entry's `id` names; `None` for another entry's id.
pub fn chosen<'p>(programs: &'p [ProgramSource], id: &str) -> Option<&'p ProgramSource> {
    if !is_entry(id) {
        return None;
    }
    programs.iter().find(|source| entry_id(source) == id)
}

/// Whether `id` is that of an Analyse entry of a program.
pub(crate) fn is_entry(id: &str) -> bool {
    id.starts_with(PROGRAM_PREFIX)
}

/// The track a program is started on from the lane of `track`: that of the first run `store` shows it of.
pub fn input_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    runs_over(store, track).first().map(|run| TrackRef { run: *run, track })
}

/// The Analyse entry of each of `programs` on the lane of `track`, off with the reason where it does not read the lane;
/// none for a track `store` does not show.
pub(crate) fn analyse_entries(store: &Store, track: TrackId, programs: &[ProgramSource]) -> Vec<Offer> {
    if programs.is_empty() {
        return Vec::new();
    }
    let Some(input) = input_of(store, track) else { return Vec::new() };
    programs.iter().map(|source| entry(source, source.run.takes(store, input).err())).collect()
}

/// The Analyse entry of `source`, off for the reason `off` gives.
fn entry(source: &ProgramSource, off: Option<String>) -> Offer {
    let mut about: String = source.about.chars().take(ABOUT_MAX).collect();
    if about.len() < source.about.len() {
        about.push('…');
    }
    let network = if source.has_network {
        " It has the network and may send them on."
    } else {
        ""
    };
    Offer {
        id: entry_id(source),
        label: source.label.clone(),
        hover: format!(
            "{about} Runs `{}` of the program `{}`, which gets this lane's data alone.{network}",
            source.pipeline, source.program
        ),
        off,
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// A program lane's own entries beside Compute: Remove.
pub(crate) fn settings_entries() -> Vec<Offer> {
    const HOVER: &str = "Takes every track the program made here off the timeline and out of the project. The program and \
                         the lane it reads stay as they are.";
    vec![remove(REMOVE, ("Remove tracks", HOVER))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{ProgramJob, RunProgram};
    use std::sync::Arc;
    use sw_api_types::RunId;
    use wire_weaver::call::BoxFuture;

    /// A program that reads nothing.
    struct Idle;

    impl RunProgram for Idle {
        fn takes(&self, _: &Store, _: TrackRef) -> Result<(), String> {
            Err("It reads nothing.".to_owned())
        }

        fn check(&self, _: &str) -> Result<(), String> {
            Ok(())
        }

        fn run(&self, _: ProgramJob) -> BoxFuture<'static, Result<Option<RunId>, String>> {
            Box::pin(core::future::ready(Ok(None)))
        }
    }

    fn source(program: &str, has_network: bool) -> ProgramSource {
        ProgramSource {
            program: program.to_owned(),
            pipeline: "edges".to_owned(),
            label: "Edges".to_owned(),
            about: "Finds edges.".to_owned(),
            version: "1.0.0".to_owned(),
            has_network,
            run: Arc::new(Idle),
        }
    }

    #[test]
    fn an_entry_names_its_program_also_where_the_ids_are_long() {
        let programs = [source("tool", false), source(&"long".repeat(32), false)];
        for wanted in &programs {
            let id = entry(wanted, None).id;
            assert!(id.len() <= ID_MAX, "it fits with a track before it: {id}");
            let found = chosen(&programs, &id).map(|found| found.program.as_str());
            assert_eq!(found, Some(wanted.program.as_str()), "what a click starts");
        }
        assert!(chosen(&programs, "analyse.table").is_none(), "another entry");
    }

    #[test]
    fn an_entry_says_that_its_program_has_the_network() {
        assert!(entry(&source("tool", true), None).hover.contains("the network"), "before the click");
        assert!(!entry(&source("tool", false), None).hover.contains("the network"), "only then");
    }
}
