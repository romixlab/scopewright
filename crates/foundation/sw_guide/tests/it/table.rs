//! The table of abilities in the program is what the `agents` blocks of `features/` say. `UPDATE_SNAPSHOTS=1` writes it.

use sl_features::{Ability, Agents, Reach, Tracker};
use std::path::{Path, PathBuf};
use sw_guide::AREAS;

/// What stands above the rows.
const HEAD: &str = "\
//! The abilities of the app, a row for each `agents` block of `features/`. Written by `tests/it/table.rs`; do not edit.

use crate::ability::Ability;

/// The abilities, in the order of the features.
pub(crate) const ABILITIES: &[Ability] = &[
";

/// A list as the source of a slice.
fn slice(list: &[String]) -> String {
    let entries: Vec<String> = list.iter().map(|entry| format!("{entry:?}")).collect();
    format!("&[{}]", entries.join(", "))
}

/// The row of the feature `id`.
fn row(id: &str, ability: &Ability) -> String {
    let Ability { area, can, reach, lacks, words } = ability;
    let (reach, words) = (slice(reach), slice(words));
    format!("    Ability {{ feature: {id:?}, area: {area:?}, can: {can:?}, reach: {reach}, lacks: {lacks:?}, words: {words} }},\n")
}

/// Why the block of the feature `id` cannot be told, a line each.
fn faults(id: &str, ability: &Ability) -> Vec<String> {
    let mut out = Vec::new();
    if AREAS.iter().all(|area| area.name != ability.area) {
        let names: Vec<&str> = AREAS.iter().map(|area| area.name).collect();
        out.push(format!("{id}: no area `{}`; there are {}", ability.area, names.join(", ")));
    }
    if ability.reach.is_empty() {
        out.push(format!("{id}: `reach` is empty"));
    }
    let bad = ability.reach.iter().filter(|reach| Reach::parse(reach).is_none());
    out.extend(bad.map(|reach| format!("{id}: `{reach}` is no way to reach an ability (`spl explain feature-agents-reach`)")));
    out
}

/// The source of the table for the features of the repo at `root`.
fn table(root: &Path) -> String {
    let tracker = Tracker::load(root);
    let mut wrong: Vec<String> = tracker.problems.iter().map(|problem| format!("{}: {}", problem.path, problem.message)).collect();
    let mut out = HEAD.to_owned();
    for entry in &tracker.features {
        if let Some(Agents::Can(ability)) = &entry.feature.agents {
            let id = entry.feature.id.to_string();
            wrong.extend(faults(&id, ability));
            out.push_str(&row(&id, ability));
        }
    }
    assert!(wrong.is_empty(), "the features cannot be read whole:\n{}", wrong.join("\n"));
    out + "];\n"
}

#[test]
fn the_table_is_what_the_features_say() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root: PathBuf = here.ancestors().nth(3).expect("the crate sits in crates/foundation").to_owned();
    let path = here.join("src/table.rs");
    let table = table(&root);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, table).expect("the table writes");
        return;
    }
    let kept = std::fs::read_to_string(&path).expect("the table reads").replace("\r\n", "\n");
    assert!(
        kept == table,
        "{} differs from features/: write it with `UPDATE_SNAPSHOTS=1 cargo nextest run -p sw_guide -E 'test(table)'`",
        path.display()
    );
}

#[test]
fn a_row_holds_the_block_as_it_is() {
    let ability = Ability {
        area: "can".to_owned(),
        can: "Say \"hello\" to a bus.".to_owned(),
        reach: vec!["session.can.send".to_owned(), "window".to_owned()],
        lacks: Some("It hears nothing.".to_owned()),
        words: Vec::new(),
    };
    assert_eq!(
        row("CAN-1", &ability),
        "    Ability { feature: \"CAN-1\", area: \"can\", can: \"Say \\\"hello\\\" to a bus.\", \
         reach: &[\"session.can.send\", \"window\"], lacks: Some(\"It hears nothing.\"), words: &[] },\n"
    );
    assert!(faults("CAN-1", &ability).is_empty());
    let wrong = Ability {
        area: "nowhere".to_owned(),
        reach: vec!["data".to_owned()],
        ..ability
    };
    assert_eq!(faults("CAN-1", &wrong).len(), 2);
}
