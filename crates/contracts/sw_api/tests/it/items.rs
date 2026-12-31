//! The crates of item types against their JSON schemas: each type of a crate stands in the crate's working snapshot.

use crate::release::UNRELEASED;
use serde_json::Value;
use std::path::Path;
use sw_items::ItemCrate;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_self::{ApiBundleOwned, TypeLocationOwned, TypeOwned};

/// The crates of item types.
const CRATES: [ItemCrate; 4] = [sw_items::ITEMS, sw_net_items::ITEMS, sw_usb_items::ITEMS, sw_can_items::ITEMS];

/// The names of the types that `krate` itself defines.
fn types(krate: &ItemCrate) -> Vec<String> {
    let bundle = ApiBundleOwned::from_ww_bytes_owned(krate.bundle).expect("the bundle decodes");
    let own = krate.version.make_owned();
    let named = bundle.types.iter().filter_map(|location| {
        let TypeLocationOwned::InLine { ty, crate_idx } = location else {
            return None;
        };
        let name = match ty {
            TypeOwned::Struct(held) => held.ident.clone(),
            TypeOwned::Enum(held) => held.ident.clone(),
            _ => return None,
        };
        (*bundle.crate_version(crate_idx.0).ok()? == own).then_some(name)
    });
    named.collect()
}

#[test]
fn every_type_of_an_item_crate_is_in_its_schema() {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("sw_api sits in crates/contracts");
    let dirs = std::fs::read_dir(contracts).expect("crates/contracts reads");
    let found = dirs.filter(|dir| dir.as_ref().expect("it reads").file_name().to_string_lossy().ends_with("_items"));
    assert_eq!(found.count(), CRATES.len(), "each crate of item types is in CRATES");
    let mut missing = Vec::new();
    for krate in &CRATES {
        let text = std::fs::read_to_string(contracts.join(krate.version.crate_id).join(UNRELEASED)).expect("the snapshot reads");
        let schema: Value = serde_json::from_str(&text).expect("the snapshot is JSON");
        let types = types(krate);
        assert!(!types.is_empty(), "{} defines types", krate.version.crate_id);
        let known = |name: &str| schema["$defs"].get(name.rsplit("::").next().unwrap_or(name)).is_some();
        missing.extend(types.iter().filter(|name| !known(name)).map(|name| format!("{}::{name}", krate.version.crate_id)));
        let wire = format!("w{}.{}", krate.wire.line.0, krate.wire.revision.0);
        assert_eq!(schema["wire"], *wire, "{}", krate.version.crate_id);
    }
    assert_eq!(missing, [""; 0], "add them to the $defs of schema/unreleased.json");
}
