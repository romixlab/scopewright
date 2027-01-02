//! What an entry of a panel names: an item of a device, or a setting of the project.

use std::sync::Arc;
use sw_settings::project_keys;
use ww_panel::{KindOwned, PanelOwned, UseIndex, UseKindOwned};

/// What one entry of a panel stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound<'p> {
    /// An item of the device of the entry `device`: a property, a stream or a method.
    Item {
        /// The entry of the device.
        device: UseIndex,
        /// The path of names to the item: `output.voltage`.
        path: &'p str,
    },
    /// The setting of the project with this key.
    Setting(&'static str),
    /// Nothing, for this reason.
    Nothing(&'static str),
}

/// The reason of an entry that a module gives a value.
const NO_MODULE: &str = "A panel file has no module behind it that gives this value";

/// What the entry `of` of `panel` stands for.
pub fn bound(panel: &PanelOwned, of: UseIndex) -> Bound<'_> {
    let Some(entry) = panel.uses.get(usize::from(of.get())) else {
        return Bound::Nothing("The panel has no such entry");
    };
    match &entry.kind {
        UseKindOwned::Item { device: Some(device), path } | UseKindOwned::Track { device: Some(device), path } => {
            Bound::Item { device: *device, path }
        }
        UseKindOwned::Item { device: None, .. } | UseKindOwned::Track { device: None, .. } => {
            Bound::Nothing("A panel file belongs to no device: name the device that has this item")
        }
        UseKindOwned::Setting => match setting(&entry.id) {
            Some(key) => Bound::Setting(key),
            None => Bound::Nothing("A project has no setting of this name"),
        },
        UseKindOwned::Value { .. } | UseKindOwned::Table { .. } | UseKindOwned::Call { .. } => Bound::Nothing(NO_MODULE),
        UseKindOwned::Device { .. } => Bound::Nothing("This names a device, not an item of it"),
        UseKindOwned::Unknown(_) => Bound::Nothing("This version does not know this kind of entry"),
    }
}

/// The key of the setting an entry names. The id of an entry has no dots, so each dot of the key is written as
/// `-`. An underscore may be written as `-` too.
///
/// ```
/// use sw_panel_files::bind::setting;
///
/// assert_eq!(setting("timeline-fold-lanes"), Some("timeline.fold_lanes"));
/// assert_eq!(setting("timeline-fold_lanes"), Some("timeline.fold_lanes"));
/// assert_eq!(setting("agents-data-asks"), None);
/// ```
pub fn setting(id: &str) -> Option<&'static str> {
    let id = id.replace('_', "-");
    project_keys::all().find(|key| key.replace(['.', '_'], "-") == id)
}

/// A device a panel works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    /// The number of its entry.
    pub entry: UseIndex,
    /// The name the panel has for it.
    pub id: String,
    /// The crate of its API.
    pub api: String,
    /// What the panel says of it.
    pub help: String,
    /// The full names of the items and the fields of items the panel uses, each once.
    pub items: Arc<[String]>,
}

/// The devices of `panel`.
pub fn devices(panel: &PanelOwned) -> Vec<DeviceEntry> {
    let entries = || (0..=u8::MAX).map(UseIndex::new).zip(&panel.uses);
    let of_device = |(at, entry): (UseIndex, &ww_panel::UseOwned)| {
        let UseKindOwned::Device { api } = &entry.kind else {
            return None;
        };
        let mut items: Vec<String> = entries()
            .filter_map(|(of, _)| match bound(panel, of) {
                Bound::Item { device, path } if device == at => Some(path.to_owned()),
                _ => None,
            })
            .collect();
        items.sort_unstable();
        items.dedup();
        Some(DeviceEntry {
            entry: at,
            id: entry.id.clone(),
            api: api.clone(),
            help: entry.help.clone(),
            items: items.into(),
        })
    };
    entries().filter_map(of_device).collect()
}

/// The entry that a part of this kind shows, sets or calls.
pub fn binding(kind: &KindOwned) -> Option<UseIndex> {
    match kind {
        KindOwned::Reading { of, .. }
        | KindOwned::Progress { of, .. }
        | KindOwned::Status { of }
        | KindOwned::Chart { of, .. }
        | KindOwned::Table { of } => Some(*of),
        KindOwned::Field { to, .. } | KindOwned::Slider { to, .. } | KindOwned::Switch { to } | KindOwned::Choice { to, .. } => Some(*to),
        KindOwned::Button { does } => Some(*does),
        _ => None,
    }
}

/// Whether a part of this kind changes something: it sets a value or calls.
pub fn is_control(kind: &KindOwned) -> bool {
    matches!(
        kind,
        KindOwned::Field { .. } | KindOwned::Slider { .. } | KindOwned::Switch { .. } | KindOwned::Choice { .. } | KindOwned::Button { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::{Bound, binding, bound, devices, setting};
    use crate::file::PanelFile;
    use sw_settings::project_keys;

    const PANEL: &str = r#"panel p title="Supply" words=1 {
    uses {
        device psu api="bench_supply"
        setting timeline-fold-lanes help="Folds the lanes"
        setting agents-data-asks help="Asks"
        value energy unit=Wh help="Energy"
    }
    reading v of="psu.output.voltage" label="Part"
    field set to="psu.output.voltage" label="Part"
    switch fold to=timeline-fold-lanes label="Part"
    switch asks to=agents-data-asks label="Part"
    reading e of=energy label="Part"
}
"#;

    #[test]
    fn each_part_finds_what_it_names() {
        let mut file = PanelFile::default();
        file.take(PANEL.as_bytes());
        let panel = file.panel().unwrap_or_else(|| panic!("{:?}", file.trouble()));
        let of = |id: &str| {
            let node = panel.nodes.iter().find(|node| node.id == id).expect("the panel has it");
            bound(panel, binding(&node.kind).expect("it is bound"))
        };
        let Bound::Item { path, .. } = of("v") else {
            panic!("{:?}", of("v"));
        };
        assert_eq!(path, "output.voltage");
        assert_eq!(of("fold"), Bound::Setting("timeline.fold_lanes"));
        assert!(matches!(of("asks"), Bound::Nothing(_)), "a project may not set it");
        assert!(matches!(of("e"), Bound::Nothing(_)), "no module gives it");
        let devices = devices(panel);
        let [psu] = devices.as_slice() else {
            panic!("{devices:?}");
        };
        assert_eq!((psu.id.as_str(), psu.api.as_str()), ("psu", "bench_supply"));
        assert_eq!(*psu.items, ["output.voltage".to_owned()], "an item used twice is followed once");
    }

    #[test]
    fn no_two_settings_have_the_same_id() {
        for key in project_keys::all() {
            assert_eq!(setting(&key.replace(['.', '_'], "-")), Some(key));
        }
    }
}
