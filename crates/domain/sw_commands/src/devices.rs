//! The devices mounted under their roles: `devices.<role>`, a keyed array of mount slots.

use futures_channel::mpsc;
use futures_lite::stream;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::role_is_valid;
use sw_devices::Roles;
use sw_session_host::lock::locked;
use wire_weaver::ValidIndicesOwned;
use wire_weaver::call::{Error, ErrorKind, ItemStream};
use wire_weaver::slot::{MountBackend, MountCell};
use wire_weaver::ww_api::mount::{MountNameOwned, MountPresenceOwned};
use ww_api::prelude::{MaxLen, UNib32};
use ww_keyed::KeyEvent;
use ww_si::Seq;
use ww_si::units::Event;

/// Most roles devices are mounted under.
pub const DEVICES_MAX: usize = 64;

/// Most callers that follow the roles at once (`devices_keys`); one more replaces the oldest.
pub const KEY_WATCHERS_MAX: usize = 16;

/// Most role events a watcher that does not read is behind before it is dropped.
const KEY_EVENTS_MAX: usize = DEVICES_MAX;

type KeyEventOf = KeyEvent<u32, MountNameOwned>;
type Watcher = mpsc::Sender<Result<KeyEventOf, Error>>;

/// What is under a role now, then each change of it, until the session ends.
pub type Presences = ItemStream<MountPresenceOwned>;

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
            Self::BadRole { role } => write!(f, "{role:?} is not a role: letters, digits, '-' and '_' only"),
            Self::TooMany { max } => write!(f, "{max} roles have devices already"),
        }
    }
}

impl core::error::Error for MountError {}

/// One role's slot; its index in [Devices] is its position, kept for the life of the process.
struct Slot {
    role: String,
    cell: Arc<MountCell>,
    /// The hub's key of the device mounted; `None` for an empty slot and for a device not from the hub.
    key: Option<String>,
    /// A device is mounted.
    filled: bool,
}

impl Slot {
    /// Takes its device out.
    fn empty(&mut self) {
        self.cell.unmount();
        self.key = None;
        self.filled = false;
    }
}

/// Which device of the hub each role has, read from the roles at one revision.
pub struct Seating {
    revision: Seq<Event, u64>,
    /// The roles by the key of their device.
    roles: BTreeMap<String, String>,
}

impl Seating {
    /// Which device each of `roles` has now.
    #[must_use]
    pub fn of(roles: &Roles) -> Self {
        let bound = roles.bindings().iter().filter_map(|binding| {
            let device = binding.device.as_ref()?;
            Some((device.key.clone(), binding.role.clone()))
        });
        Self { revision: roles.revision(), roles: bound.collect() }
    }
}

/// The roles and their slots.
#[derive(Default)]
pub struct Devices {
    state: Mutex<State>,
}

struct State {
    slots: Vec<Slot>,
    watchers: Vec<Watcher>,
    /// Takes the presences of each new slot.
    arrivals: mpsc::Sender<Presences>,
    /// The other end of `arrivals`, until the first slot's presences are followed.
    unfollowed: Option<mpsc::Receiver<Presences>>,
    /// The devices opened through the hub by their keys, mounted or not.
    opened: BTreeMap<String, Arc<dyn MountBackend>>,
    /// The revision of the seating applied last.
    seated: Seq<Event, u64>,
}

impl Default for State {
    fn default() -> Self {
        let (arrivals, unfollowed) = mpsc::channel(DEVICES_MAX);
        Self {
            slots: Vec::new(),
            watchers: Vec::new(),
            arrivals,
            unfollowed: Some(unfollowed),
            opened: BTreeMap::new(),
            seated: Seq::default(),
        }
    }
}

impl State {
    /// Mounts `backend` under `role`, the device of `key` when it came from the hub.
    fn mount(&mut self, role: &str, key: Option<String>, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        if !role_is_valid(role) {
            return Err(MountError::BadRole { role: role.to_owned() });
        }
        if let Some(at) = self.slots.iter().position(|slot| slot.role == role) {
            let slot = self.slots.get_mut(at).expect("found at this position");
            slot.cell.mount(backend);
            slot.key = key;
            slot.filled = true;
            return Ok(index(at));
        }
        if self.slots.len() >= DEVICES_MAX {
            return Err(MountError::TooMany { max: DEVICES_MAX });
        }
        let cell = Arc::new(MountCell::new());
        cell.mount(backend);
        // The channel holds every slot there can be, and fails only once the follower is gone with its thread.
        if self.arrivals.try_send(cell.presence_changes()).is_err() {
            not_followed(role);
        }
        self.slots.push(Slot { role: role.to_owned(), cell, key, filled: true });
        let at = index(self.slots.len() - 1);
        let added = KeyEvent::Added { index: at, key: name(role) };
        self.watchers.retain_mut(|watcher| watcher.try_send(Ok(added.clone())).is_ok());
        Ok(at)
    }
}

impl Devices {
    fn lock(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// Mounts `backend` under `role`; answers the role's index.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX] roles.
    pub fn mount(&self, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        self.lock().mount(role, None, backend)
    }

    /// Keeps `backend`, the device of `key` opened through the hub, for [Self::seat] to mount in place of an earlier
    /// connection to it.
    pub fn open(&self, key: &str, backend: Arc<dyn MountBackend>) {
        self.close(key);
        self.lock().opened.insert(key.to_owned(), backend);
    }

    /// Forgets the device of `key` and empties the slot it is in; whether a slot was emptied.
    pub fn close(&self, key: &str) -> bool {
        let mut state = self.lock();
        state.opened.remove(key);
        let mut emptied = false;
        for slot in state.slots.iter_mut().filter(|slot| slot.key.as_deref() == Some(key)) {
            slot.empty();
            emptied = true;
        }
        emptied
    }

    /// Mounts each opened device under the role `seating` gives it, as `mounted` wraps it for its role and key, and takes it out of any
    /// other: a role never reaches a device that is not its own. A seating older than the last changes nothing.
    /// Whether a slot was mounted or emptied.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX] roles.
    pub fn seat(
        &self,
        seating: &Seating,
        mounted: impl Fn(&str, &str, Arc<dyn MountBackend>) -> Arc<dyn MountBackend>,
    ) -> Result<bool, MountError> {
        let mut state = self.lock();
        if seating.revision.is_before(state.seated) {
            return Ok(false);
        }
        state.seated = seating.revision;
        let mut changed = false;
        for slot in &mut state.slots {
            let stays = slot.key.as_ref().is_none_or(|key| seating.roles.get(key) == Some(&slot.role));
            if !stays {
                slot.empty();
                changed = true;
            }
        }
        let opened: Vec<_> = state.opened.iter().map(|(key, backend)| (key.clone(), backend.clone())).collect();
        for (key, backend) in opened {
            let Some(role) = seating.roles.get(&key) else { continue };
            if !state.slots.iter().any(|slot| slot.key.as_ref() == Some(&key)) {
                let backend = mounted(role, &key, backend);
                state.mount(role, Some(key), backend)?;
                changed = true;
            }
        }
        Ok(changed)
    }

    /// Takes the device under `role` out, keeping the role's index; whether the role has a slot.
    pub fn unmount(&self, role: &str) -> bool {
        let mut state = self.lock();
        let Some(slot) = state.slots.iter_mut().find(|slot| slot.role == role) else {
            return false;
        };
        slot.empty();
        true
    }

    /// The presences of each slot as it comes, once: to the first caller after a device was mounted.
    pub fn arrivals(&self) -> Option<mpsc::Receiver<Presences>> {
        let mut state = self.lock();
        if state.slots.is_empty() { None } else { state.unfollowed.take() }
    }

    /// The slot at `index`.
    ///
    /// # Errors
    ///
    /// No role has this index.
    pub fn slot(&self, at: u32) -> Result<Arc<MountCell>, Error> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at));
        slot.map(|slot| slot.cell.clone()).ok_or_else(|| no_device(at))
    }

    /// Each role with its slot, in the order of their indices.
    pub fn mounted(&self) -> Vec<(String, Arc<MountCell>)> {
        self.lock().slots.iter().map(|slot| (slot.role.clone(), slot.cell.clone())).collect()
    }

    /// The hub's key of the device under `role`; `None` for an empty role and for a device not from the hub.
    pub fn key_of(&self, role: &str) -> Option<String> {
        self.lock().slots.iter().find(|slot| slot.role == role).and_then(|slot| slot.key.clone())
    }

    /// The indices of the roles: from 0 to the last role's.
    pub fn valid_indices(&self) -> ValidIndicesOwned {
        let end = UNib32(index(self.lock().slots.len()));
        ValidIndicesOwned::Range(UNib32(0)..end)
    }

    /// The role at `index`, as a mount name.
    ///
    /// # Errors
    ///
    /// No role has this index.
    pub fn key(&self, at: u32) -> Result<MountNameOwned, Error> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at));
        slot.map(|slot| name(&slot.role)).ok_or_else(|| no_device(at))
    }

    /// The role at `index`, `None` past the last.
    pub fn role(&self, at: u32) -> Option<String> {
        let state = self.lock();
        usize::try_from(at).ok().and_then(|at| state.slots.get(at)).map(|slot| slot.role.clone())
    }

    /// The role at `at`, and the hub's key of the device mounted there, `None` in it for one not from the hub; the
    /// outer `None` while the slot is empty.
    pub fn seat_of(&self, at: u32) -> Option<(String, Option<Option<String>>)> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at))?;
        Some((slot.role.clone(), slot.filled.then(|| slot.key.clone())))
    }

    /// The index of `role`.
    // spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
    pub fn index_of(&self, role: &str) -> Option<u32> {
        self.lock().slots.iter().position(|slot| slot.role == role).map(index)
    }

    /// Each role now, then each new one.
    pub fn keys(&self) -> ItemStream<KeyEventOf> {
        let mut state = self.lock();
        let now: Vec<_> = state
            .slots
            .iter()
            .enumerate()
            .map(|(at, slot)| Ok(KeyEvent::Added { index: index(at), key: name(&slot.role) }))
            .collect();
        let (watcher, added) = mpsc::channel(KEY_EVENTS_MAX);
        if state.watchers.len() >= KEY_WATCHERS_MAX {
            state.watchers.remove(0);
        }
        state.watchers.push(watcher);
        Box::pin(futures_lite::StreamExt::chain(stream::iter(now), added))
    }
}

/// The session does not tell when the sources of the new `role` change: its follower did not start or is gone.
fn not_followed(role: &str) {
    logweaver_marks::warn!(name: "sources.role_not_followed", "a change of the sources of {role} is not told", role: str = role);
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
