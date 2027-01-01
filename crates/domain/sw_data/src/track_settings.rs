//! What a project sets for one of its tracks, at a path below a folder of `settings`: `settings/orientation/00000000000004d2`.
//!
//! Such a value is no setting of the app: no page lists it beside them, and the track's lane or view is where a person changes it.
//! How the numbers of a track say an orientation is `eventfull_orientation`'s. The model that turns by them is here (TL-385): the
//! path of a mesh file of the project, as TOML.

use crate::settings::{SETTINGS_MAX, path_of, stored_at};
use eventfull_core::TrackId;
use eventfull_store::Store;
use sw_api_types::DataRoot;

/// The folder, below `settings/`, of the models of tracks.
const MODELS: &str = "orientation_model";

/// Whether `key`, the path of a setting below `settings/`, belongs to one track: it lies in a folder, as no setting does.
#[must_use]
pub fn is_of_track(key: &str) -> bool {
    key.contains('/')
}

/// The key of the model that turns as `track` says: `orientation_model/00000000000004d2`.
#[must_use]
pub fn model_key(track: TrackId) -> String {
    format!("{MODELS}/{:016x}", track.0)
}

/// The track whose model the setting `key` is; `None` for any other key.
#[must_use]
pub fn of_model(key: &str) -> Option<TrackId> {
    let track = key.strip_prefix(MODELS)?.strip_prefix('/')?;
    let id = TrackId(u64::from_str_radix(track, 16).ok()?);
    // one track has one key
    (model_key(id) == key).then_some(id)
}

/// The value of a model that is the mesh file `path` of the project.
#[must_use]
pub fn model_value(path: &str) -> String {
    format!("\"{path}\"")
}

/// The path of the mesh file that `value` names; `None` for a value that is no file of a project.
#[must_use]
pub fn model_path(value: &str) -> Option<&str> {
    let path = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    let is_plain = !path.contains(['"', '\\']);
    (is_plain && matches!(DataRoot::split(path), Some((DataRoot::Files, _)))).then_some(path)
}

/// The mesh file that the project of `store` has for `track`; `None` for the model every track has by itself.
#[must_use]
pub fn model_of(store: &Store, track: TrackId) -> Option<String> {
    let value = stored_at(store, &path_of(&model_key(track)))?;
    model_path(&value).map(str::to_owned)
}

/// The tracks with a model of their own in the project of `store`, each with its mesh file, at most [SETTINGS_MAX].
#[must_use]
pub fn models(store: &Store) -> Vec<(TrackId, String)> {
    let paths = store.paths_below(&path_of(MODELS), None, SETTINGS_MAX).paths;
    let track = |path: String| of_model(path.strip_prefix(DataRoot::Settings.prefix())?);
    paths
        .into_iter()
        .filter_map(track)
        .filter_map(|track| Some((track, model_of(store, track)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_of_the_app_is_of_no_track() {
        assert!(is_of_track("orientation/00000000000004d2"));
        assert!(!is_of_track("timeline.fold_lanes"));
    }

    #[test]
    fn a_model_is_a_file_of_the_project_at_the_key_of_its_track() {
        let track = TrackId(0x4d2);
        assert_eq!(of_model(&model_key(track)), Some(track));
        assert_eq!(of_model("orientation_model/4d2"), None, "another way to write it");
        assert_eq!(of_model("orientation/00000000000004d2"), None);
        assert_eq!(model_path(&model_value("files/models/drone.stl")), Some("files/models/drone.stl"));
        for wrong in ["files/models/drone.stl", "\"settings/x\"", "\"../x.stl\"", "3", "\"\""] {
            assert_eq!(model_path(wrong), None, "{wrong}");
        }
    }
}
