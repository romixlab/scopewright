//! The devices mounted under their roles: `devices.<role>`, a keyed array of mount slots.

use futures_lite::stream;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::role_is_valid;
use wire_weaver::ValidIndicesOwned;
use wire_weaver::call::{Error, ErrorKind, ItemStream};
use wire_weaver::slot::{MountBackend, MountCell};
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{MaxLen, UNib32};
use ww_keyed::KeyEvent;

/// Most roles devices are mounted under.
pub const DEVICES_MAX: usize = 64;

/// Most callers that follow the roles at once (`devices_keys`); one more replaces the oldest.
pub const KEY_WATCHERS_MAX: usize = 16;

/// Most role events a watcher that does not read is behind before it is dropped.
const KEY_EVENTS_MAX: usize = DEVICES_MAX;

type KeyEventOf = KeyEvent<u32, MountNameOwned>;
type Watcher = futures_channel::mpsc::Sender<Result<KeyEventOf, Error>>;

/// Why a device could not be mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MountError {
    /// The role is empty, too long or has a character other than letters, digits and `-`.
    BadRole {
        /// The role as given.
        role: String,
    },
    /// As many roles have devices as the process holds.
    TooMany {
        /// [DEVICES_MAX].
        max: usize,
    },
}

impl core::fmt::Display for MountError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadRole { role } => write!(f, "{role:?} is not a role: letters, digits and '-' only"),
            Self::TooMany { max } => write!(f, "{max} roles have devices already"),
        }
    }
}

impl core::error::Error for MountError {}

/// One role's slot; its index in [Devices] is its position, kept for the life of the process.
struct Slot {
    role: String,
    cell: Arc<MountCell>,
}

/// The roles and their slots.
#[derive(Default)]
pub(crate) struct Devices {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    slots: Vec<Slot>,
    watchers: Vec<Watcher>,
}

impl Devices {
    fn lock(&self) -> MutexGuard<'_, State> {
        crate::locked(&self.state)
    }

    /// Mounts `backend` under `role`; answers the role's index.
    pub(crate) fn mount(&self, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        if !role_is_valid(role) {
            return Err(MountError::BadRole { role: role.to_owned() });
        }
        let mut state = self.lock();
        if let Some(at) = state.slots.iter().position(|slot| slot.role == role) {
            let slot = state.slots.get(at).expect("found at this position");
            slot.cell.mount(backend);
            return Ok(index(at));
        }
        if state.slots.len() >= DEVICES_MAX {
            return Err(MountError::TooMany { max: DEVICES_MAX });
        }
        let cell = Arc::new(MountCell::new());
        cell.mount(backend);
        state.slots.push(Slot { role: role.to_owned(), cell });
        let at = index(state.slots.len() - 1);
        let added = KeyEvent::Added { index: at, key: name(role) };
        state.watchers.retain_mut(|watcher| watcher.try_send(Ok(added.clone())).is_ok());
        Ok(at)
    }

    /// Takes the device under `role` out, keeping the role's index.
    pub(crate) fn unmount(&self, role: &str) {
        if let Some(slot) = self.lock().slots.iter().find(|slot| slot.role == role) {
            slot.cell.unmount();
        }
    }

    /// The slot at `index`.
    pub(crate) fn slot(&self, at: u32) -> Result<Arc<MountCell>, Error> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at));
        slot.map(|slot| slot.cell.clone()).ok_or_else(|| no_device(at))
    }

    /// The indices of the roles: from 0 to the last role's.
    pub(crate) fn valid_indices(&self) -> ValidIndicesOwned {
        let end = UNib32(index(self.lock().slots.len()));
        ValidIndicesOwned::Range(UNib32(0)..end)
    }

    /// The role at `index`, as a mount name.
    pub(crate) fn key(&self, at: u32) -> Result<MountNameOwned, Error> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at));
        slot.map(|slot| name(&slot.role)).ok_or_else(|| no_device(at))
    }

    /// The role at `index`, `None` past the last.
    pub(crate) fn role(&self, at: u32) -> Option<String> {
        let state = self.lock();
        usize::try_from(at).ok().and_then(|at| state.slots.get(at)).map(|slot| slot.role.clone())
    }

    /// The index of `role`.
    // spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
    pub(crate) fn index_of(&self, role: &str) -> Option<u32> {
        self.lock().slots.iter().position(|slot| slot.role == role).map(index)
    }

    /// Each role now, then each new one.
    pub(crate) fn keys(&self) -> ItemStream<KeyEventOf> {
        let mut state = self.lock();
        let now: Vec<_> = state
            .slots
            .iter()
            .enumerate()
            .map(|(at, slot)| Ok(KeyEvent::Added { index: index(at), key: name(&slot.role) }))
            .collect();
        let (watcher, added) = futures_channel::mpsc::channel(KEY_EVENTS_MAX);
        if state.watchers.len() >= KEY_WATCHERS_MAX {
            state.watchers.remove(0);
        }
        state.watchers.push(watcher);
        Box::pin(futures_lite::StreamExt::chain(stream::iter(now), added))
    }
}

/// A slot's index from its position, which [DEVICES_MAX] keeps small.
// spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
fn index(at: usize) -> u32 {
    u32::try_from(at).expect("DEVICES_MAX keeps an index in u32")
}

/// A role as a mount name; [role_is_valid] keeps it within a name's length.
fn name(role: &str) -> MountNameOwned {
    MountNameOwned(MaxLen::new(role.to_owned()).expect("a valid role fits a mount name"))
}

fn no_device(at: u32) -> Error {
    Error::new(ErrorKind::BadIndex, format!("no device at index {at}"))
}
