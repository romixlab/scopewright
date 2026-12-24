//! The inputs ticked for the common Record button, kept for each device over restarts (REC-22).

use crate::model::{Key, Shown};
use std::collections::{BTreeMap, BTreeSet};

/// Keeps the inputs ticked of each device, by the device's stable key. The product crate hands it to the panel.
pub trait Ticks: Send {
    /// The paths ticked of `device`.
    fn of(&self, device: &str) -> BTreeSet<String>;

    /// Keeps `paths` as the ones ticked of `device`; never blocks.
    fn keep(&self, device: &str, paths: &BTreeSet<String>);
}

/// The ticks of the devices the panel saw, as the store has them.
#[derive(Default)]
pub(crate) struct Kept {
    store: Option<Box<dyn Ticks>>,
    known: BTreeMap<String, Known>,
}

/// The device of a role.
struct Known {
    device: String,
    /// The paths the store has.
    paths: BTreeSet<String>,
}

impl Kept {
    pub(crate) fn over(store: Box<dyn Ticks>) -> Self {
        Self { store: Some(store), known: BTreeMap::new() }
    }

    /// Ticks what the store has of each device `shown` tells for the first time. Another device under a role takes the
    /// place of the one before; one that goes on with a recording takes its ticks too (REC-19).
    pub(crate) fn read(&mut self, shown: &Shown, ticked: &mut BTreeSet<Key>) {
        let Some(store) = &self.store else { return };
        for (role, device) in &shown.devices {
            let before = self.known.get(role);
            if before.is_some_and(|known| known.device == device.key) {
                continue;
            }
            let paths = store.of(&device.key);
            if before.is_some() && shown.records_role(role) {
                self.known.insert(role.clone(), Known { device: device.key.clone(), paths });
                continue;
            }
            if before.is_some() {
                ticked.retain(|key| key.role != *role);
            }
            ticked.extend(paths.iter().map(|path| Key { role: role.clone(), path: path.clone() }));
            self.known.insert(role.clone(), Known { device: device.key.clone(), paths });
        }
    }

    /// Tells the store of each device whose ticks changed.
    pub(crate) fn follow(&mut self, ticked: &BTreeSet<Key>) {
        let Some(store) = &self.store else { return };
        for (role, known) in &mut self.known {
            let of_role = ticked.iter().filter(|key| key.role == *role);
            let paths: BTreeSet<String> = of_role.map(|key| key.path.clone()).collect();
            if paths != known.paths {
                store.keep(&known.device, &paths);
                known.paths = paths;
            }
        }
    }
}
