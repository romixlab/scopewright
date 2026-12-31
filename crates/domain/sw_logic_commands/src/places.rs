//! Where the devices serve a trait: the analyzers of `session.logic` and the buses of `session.spi`.

use std::collections::BTreeMap;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_recording::RecordHost;
use sw_tree::{Path, TraitRef, walk};
use wire_weaver::by_path::PathOp;
use wire_weaver::slot::{BuiltFor, MountBackend};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};

/// Most elements of one array looked at.
const ELEMENTS_MAX: usize = 64;
/// Most turns of a walk: an array in an array needs one more each.
const TURNS_MAX: usize = 8;

/// The places of the mounted devices that serve the trait `named` of the crate `krate`, by role and path, at most `max`. What
/// a device does not answer for is left out.
pub async fn sources_with<H: RecordHost>(process: &H, cx: &CallContext, (krate, named): (&str, &str), max: usize) -> Vec<SourceRefOwned> {
    let mut found = Vec::new();
    for (role, mount) in process.devices().mounted() {
        let Some(device) = mount.backend() else { continue };
        let is_wanted = |reached: &TraitRef| reached.krate == krate && reached.name == named;
        let of = places(&*device, cx, &is_wanted).await;
        found.extend(of.into_iter().filter_map(|path| source_ref(&role, path)));
    }
    found.truncate(max);
    found
}

/// `path` of the device under `role`; `None` for a name longer than a source has.
fn source_ref(role: &str, path: String) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(path).ok()?,
    })
}

/// The places of `device` whose trait is `wanted`, by name.
async fn places(device: &dyn MountBackend, cx: &CallContext, wanted: &(dyn Fn(&TraitRef) -> bool + Sync)) -> Vec<String> {
    let built_for = device.api_tag().map_or(BuiltFor::Untagged, BuiltFor::Api);
    let Some(api) = device.api() else { return Vec::new() };
    let mut indices: BTreeMap<Vec<u32>, Vec<u32>> = BTreeMap::new();
    for _turn in 0..TURNS_MAX {
        let known = |path: &Path| indices.get(&path.wire()).map(Vec::as_slice);
        // a model that names a trait it does not list has no place to call
        let Ok(walked) = walk(&api, wanted, &known) else {
            return Vec::new();
        };
        if walked.unread.is_empty() {
            return walked.open.iter().filter_map(|(path, _)| path.named(&api).ok()).collect();
        }
        for path in walked.unread.iter().map(Path::wire) {
            let answer = device.request_for(cx, built_for, &path, PathOp::Read).await;
            let valid = answer.ok().and_then(|answer| answer.into_bytes().ok());
            let valid = valid.and_then(|bytes| ValidIndicesOwned::from_ww_bytes_owned(&bytes).ok());
            // one that does not answer has no element
            let valid = valid.map(|valid| valid.iter().take(ELEMENTS_MAX).collect()).unwrap_or_default();
            indices.insert(path, valid);
        }
    }
    Vec::new()
}
