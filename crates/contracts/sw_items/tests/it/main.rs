//! The item types against their API snapshots in `api_snapshots/` (wire_weaver docs/evolution).
//!
//! `WW_API_SAVE=1` saves the snapshot of the crate's current version (`just api-save`, after a release's version
//! bump), then checks.

mod recipe;

use wire_weaver_evolution::{Check, Outcome, SAVE_ENV, unreasoned_message};

/// The crate's own directory.
fn dir() -> &'static str {
    env!("CARGO_MANIFEST_DIR")
}

/// The source matches its newest snapshot not newer than the crate version, or changed only as far as its wire
/// version is bumped for. The crate version is the release's: a session never moves it. The line is stable.
#[test]
fn evolution() {
    if std::env::var_os(SAVE_ENV).is_some_and(|v| !v.is_empty() && v != "0") {
        let saved = Check::new(dir()).save(false).unwrap_or_else(|e| panic!("\n{e}"));
        assert!(!saved.is_empty(), "a crate of item types saves one snapshot");
    }
    let outcome = Check::new(dir()).strict(true).run().unwrap_or_else(|e| panic!("\n{e}"));
    if let Some(message) = unreasoned_message(outcome.unreasoned()) {
        panic!("\n{outcome}\n{message}");
    }
    let Outcome::Compared(compared) = &outcome else {
        panic!("\n{outcome}\na crate of item types has a snapshot to compare with and no API root");
    };
    let report = &compared.report;
    let wire = report.new_wire.expect("the crate declares a wire version");
    assert!(!wire.is_design_line(), "item types are stored, so their line is stable: w1.0 or later, not {wire}");
    assert_eq!(wire, sw_items::WIRE, "WIRE is the line Cargo.toml declares");
    if let Err(e) = report.check_wire() {
        panic!(
            "\n{outcome}\n{e}\nBump `wire` in [package.metadata.wire_weaver] and mark what is new with `#[since]`; \
             the crate version is the release's."
        );
    }
}

/// The crate named by its version is the crate that names the item types.
#[test]
fn items_version_names_the_crate() {
    assert_eq!(sw_items::ITEMS_VERSION.crate_id, sw_items::ITEMS_CRATE);
}
