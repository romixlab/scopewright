//! The fuzz folder is a workspace of its own, so it has its own `Cargo.lock`: it pins what the workspace's pins.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The versions and sources of each package of the lock file `file` under the workspace's root, by name.
fn pins(file: &str) -> BTreeMap<String, BTreeSet<(String, String)>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(file);
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{file}: {error}"));
    let mut pins = BTreeMap::<_, BTreeSet<_>>::new();
    for package in text.split("[[package]]").skip(1) {
        let said = |key: &str| {
            let value = package.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(" = "));
            value.map_or_else(String::new, |value| value.trim_matches('"').to_owned())
        };
        pins.entry(said("name")).or_default().insert((said("version"), said("source")));
    }
    pins
}

#[test]
fn the_fuzz_folder_pins_what_the_workspace_pins() {
    let workspace = pins("Cargo.lock");
    let fuzz = pins("fuzz/Cargo.lock");
    assert!(fuzz.contains_key("libfuzzer-sys"), "the lock file of the fuzz folder is read");
    let differ: Vec<_> = fuzz
        .iter()
        .filter(|(name, of_fuzz)| workspace.get(*name).is_some_and(|of| !of_fuzz.is_subset(of)))
        .collect();
    assert!(
        differ.is_empty(),
        "copy Cargo.lock to fuzz/Cargo.lock, then run `cargo metadata --manifest-path fuzz/Cargo.toml`: {differ:#?}"
    );
}
