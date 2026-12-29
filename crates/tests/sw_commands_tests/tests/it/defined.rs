//! Every type a run of the store names has its definition in the run (PLAT-77): what the scenario tests ask once they
//! have written their tracks.

use crate::Bench;
use eventfull_follow::undefined_types;
use ww_tape::ItemsOwned;

/// The types the runs of `bench`'s store name without their definition: of the tracks' items and units, of an
/// analysis' settings and of what the app keeps with a run.
pub(crate) fn undefined(bench: &Bench) -> Vec<String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let stored = store.snapshot().expect("the store is readable");
    let runs: Vec<_> = stored.runs.keys().chain(&stored.closed).collect();
    assert!(!runs.is_empty(), "the test wrote a run");
    let mut undefined = Vec::new();
    for run in runs {
        let described = store.described(*run).expect("the run reads");
        let kept = described.run.iter().filter_map(|record| record.application.as_ref());
        let kept = kept.map(|item| &item.ty).filter(|ty| !described.bundles.contains_key(&ty.bundle));
        // the store reads the numbers of a feed for itself, by the version of its own files
        let own: Vec<_> = described
            .own_tracks()
            .filter_map(|own| described.track_by_id(own))
            .map(|def| def.items.clone())
            .collect();
        let mut named = undefined_types(&described);
        named.retain(|ty| !own.contains(&ItemsOwned::ShrinkWrap(ty.clone())));
        undefined.extend(named.iter().chain(kept).map(|ty| format!("{}::{}", ty.krate.crate_id, ty.path)));
    }
    undefined
}
