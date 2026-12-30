//! The devices mounted under their roles: `devices.<role>`, a keyed array of mount slots. A slot in a device, which the
//! device loads an API into at run time, has an entry of its own beside it: `devices.<role>.<slot>` (DEV-40).

use crate::lock::locked;
use futures_channel::mpsc;
use futures_lite::stream;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::role_is_valid;
use sw_devices::Roles;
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

/// Most slots of devices mounted beside the devices over the life of the process.
pub const DEVICE_SLOTS_MAX: usize = 64;

/// Most entries of `devices`.
const ENTRIES_MAX: usize = DEVICES_MAX + DEVICE_SLOTS_MAX;

/// Most callers that follow the roles at once (`devices_keys`); one more replaces the oldest.
pub const KEY_WATCHERS_MAX: usize = 16;

/// Most role events a watcher that does not read is behind before it is dropped.
const KEY_EVENTS_MAX: usize = ENTRIES_MAX;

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
    /// As many slots of devices are mounted as the process holds.
    TooManySlots {
        /// [DEVICE_SLOTS_MAX].
        max: usize,
    },
}

impl core::fmt::Display for MountError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadRole { role } => write!(f, "{role:?} is not a role: letters, digits, '-' and '_' only"),
            Self::TooMany { max } => write!(f, "{max} roles have devices already"),
            Self::TooManySlots { max } => write!(f, "{max} slots of devices are mounted already"),
        }
    }
}

impl core::error::Error for MountError {}

/// What is mounted: a device under its role, or a slot of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seated<'a> {
    /// The entry of `devices`: the role, or for a slot of its device `<role>.<slot>`.
    pub name: &'a str,
    /// The role of the device.
    pub role: &'a str,
    /// The hub's key of the device.
    pub key: &'a str,
}

impl Seated<'_> {
    /// Whether it is a slot of the device and not the device itself.
    #[must_use]
    pub fn is_slot(&self) -> bool {
        self.name != self.role
    }
}

/// One entry; its index in [Devices] is its position, kept for the life of the process.
struct Slot {
    /// The role, or for a slot of its device `<role>.<slot>`.
    name: String,
    /// The role of the device.
    role: String,
    cell: Arc<MountCell>,
    /// The hub's key of the device mounted; `None` for an empty slot and for a device not from the hub.
    key: Option<String>,
    /// A device is mounted.
    filled: bool,
}

impl Slot {
    /// Whether it is a slot of a device and not a device.
    fn is_inner(&self) -> bool {
        self.name != self.role
    }

    /// Takes its device out.
    fn empty(&mut self) {
        self.cell.unmount();
        self.key = None;
        self.filled = false;
    }
}

/// A device opened through the hub.
struct Opened {
    backend: Arc<dyn MountBackend>,
    /// Its slots by their names below it.
    slots: Vec<(String, Arc<dyn MountBackend>)>,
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
    opened: BTreeMap<String, Opened>,
    /// The revision of the seating applied last.
    seated: Seq<Event, u64>,
}

impl Default for State {
    fn default() -> Self {
        let (arrivals, unfollowed) = mpsc::channel(ENTRIES_MAX);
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
    /// Mounts `backend` as the entry `name` of the device under `role`, that of `key` when it came from the hub.
    fn mount(&mut self, (name, role): (&str, &str), key: Option<String>, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        if !role_is_valid(role) {
            return Err(MountError::BadRole { role: role.to_owned() });
        }
        if let Some(at) = self.slots.iter().position(|slot| slot.name == name) {
            let slot = self.slots.get_mut(at).expect("found at this position");
            slot.cell.mount(backend);
            slot.key = key;
            slot.filled = true;
            return Ok(index(at));
        }
        let is_inner = name != role;
        let (max, full) = if is_inner {
            (DEVICE_SLOTS_MAX, MountError::TooManySlots { max: DEVICE_SLOTS_MAX })
        } else {
            (DEVICES_MAX, MountError::TooMany { max: DEVICES_MAX })
        };
        if self.slots.iter().filter(|slot| slot.is_inner() == is_inner).count() >= max {
            return Err(full);
        }
        let Some(key_name) = mount_name(name) else {
            return Err(MountError::BadRole { role: name.to_owned() });
        };
        let cell = Arc::new(MountCell::new());
        cell.mount(backend);
        // The channel holds every entry there can be, and fails only once the follower is gone with its thread.
        if self.arrivals.try_send(cell.presence_changes()).is_err() {
            not_followed(name);
        }
        self.slots.push(Slot {
            name: name.to_owned(),
            role: role.to_owned(),
            cell,
            key,
            filled: true,
        });
        let at = index(self.slots.len() - 1);
        let added = KeyEvent::Added { index: at, key: key_name };
        self.watchers.retain_mut(|watcher| watcher.try_send(Ok(added.clone())).is_ok());
        Ok(at)
    }

    /// Mounts the slots of the device of `key` under `role`, as `mounted` wraps each. One past [DEVICE_SLOTS_MAX] is left out:
    /// the device works without it.
    fn mount_slots(&mut self, (role, key): (&str, &str), mounted: &dyn Fn(Seated<'_>, Arc<dyn MountBackend>) -> Arc<dyn MountBackend>) {
        let slots = self.opened.get(key).map(|opened| opened.slots.clone()).unwrap_or_default();
        for (slot, backend) in slots {
            let name = format!("{role}.{slot}");
            let backend = mounted(Seated { name: &name, role, key }, backend);
            if let Err(error) = self.mount((&name, role), Some(key.to_owned()), backend) {
                slot_not_mounted(&name, &error);
            }
        }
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
        self.lock().mount((role, role), None, backend)
    }

    /// Keeps `backend`, the device of `key` opened through the hub, with its `slots` by their names below it, for [Self::seat]
    /// to mount in place of an earlier connection to it.
    pub fn open(&self, key: &str, backend: Arc<dyn MountBackend>, slots: Vec<(String, Arc<dyn MountBackend>)>) {
        self.close(key);
        self.lock().opened.insert(key.to_owned(), Opened { backend, slots });
    }

    /// Forgets the device of `key` and empties its entry and those of its slots; whether one was emptied.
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

    /// Mounts each opened device with its slots under the role `seating` gives it, as `mounted` wraps each, and takes it out of any
    /// other: a role never reaches a device that is not its own. A seating older than the last changes nothing.
    /// Whether a slot was mounted or emptied.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX] roles.
    pub fn seat(
        &self,
        seating: &Seating,
        mounted: impl Fn(Seated<'_>, Arc<dyn MountBackend>) -> Arc<dyn MountBackend>,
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
        let opened: Vec<_> = state.opened.iter().map(|(key, opened)| (key.clone(), opened.backend.clone())).collect();
        for (key, backend) in opened {
            let Some(role) = seating.roles.get(&key) else { continue };
            if !state.slots.iter().any(|slot| slot.key.as_ref() == Some(&key)) {
                let backend = mounted(Seated { name: role, role, key: &key }, backend);
                state.mount((role, role), Some(key.clone()), backend)?;
                state.mount_slots((role, &key), &mounted);
                changed = true;
            }
        }
        Ok(changed)
    }

    /// Takes the device under `role` out with its slots, keeping their indices; whether the role has an entry.
    pub fn unmount(&self, role: &str) -> bool {
        let mut state = self.lock();
        let mut found = false;
        for slot in state.slots.iter_mut().filter(|slot| slot.role == role) {
            slot.empty();
            found = true;
        }
        found
    }

    /// The presences of each device and of each slot of it as it comes, once: to the first caller after a device was mounted.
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

    /// Each role with the entry of its device, in the order of their indices; no slots of a device.
    pub fn mounted(&self) -> Vec<(String, Arc<MountCell>)> {
        let state = self.lock();
        let devices = state.slots.iter().filter(|slot| !slot.is_inner());
        devices.map(|slot| (slot.role.clone(), slot.cell.clone())).collect()
    }

    /// The slots of the device under `role` by their names below it, `hub`, in the order of their indices.
    pub fn slots_of(&self, role: &str) -> Vec<(String, Arc<MountCell>)> {
        let state = self.lock();
        let of_role = state.slots.iter().filter(|slot| slot.is_inner() && slot.role == role);
        let named = of_role.filter_map(|slot| Some((slot.name.strip_prefix(role)?.strip_prefix('.')?, &slot.cell)));
        named.map(|(name, cell)| (name.to_owned(), cell.clone())).collect()
    }

    /// The slot of a device at `at`: its entry's name, `<role>.<slot>`, and what is loaded in it. `None` for a device itself.
    pub fn inner_at(&self, at: u32) -> Option<(String, Arc<MountCell>)> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at))?;
        slot.is_inner().then(|| (slot.name.clone(), slot.cell.clone()))
    }

    /// The hub's key of the device under `role`; `None` for an empty role and for a device not from the hub.
    pub fn key_of(&self, role: &str) -> Option<String> {
        self.lock().slots.iter().find(|slot| slot.name == role).and_then(|slot| slot.key.clone())
    }

    /// The indices of the entries: from 0 to the last one's.
    pub fn valid_indices(&self) -> ValidIndicesOwned {
        let end = UNib32(index(self.lock().slots.len()));
        ValidIndicesOwned::Range(UNib32(0)..end)
    }

    /// The entry at `index`, a role or a slot of its device, as a mount name.
    ///
    /// # Errors
    ///
    /// No entry has this index.
    pub fn key(&self, at: u32) -> Result<MountNameOwned, Error> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at));
        slot.and_then(|slot| mount_name(&slot.name)).ok_or_else(|| no_device(at))
    }

    /// The entry at `index`, a role or a slot of its device; `None` past the last.
    pub fn role(&self, at: u32) -> Option<String> {
        let state = self.lock();
        usize::try_from(at).ok().and_then(|at| state.slots.get(at)).map(|slot| slot.name.clone())
    }

    /// The role of the device at `at`, also for a slot of it, and the hub's key of the device mounted there: the inner
    /// `None` for one not from the hub, the outer one while the slot is empty.
    pub fn seat_of(&self, at: u32) -> Option<(String, Option<Option<String>>)> {
        let state = self.lock();
        let slot = usize::try_from(at).ok().and_then(|at| state.slots.get(at))?;
        Some((slot.role.clone(), slot.filled.then(|| slot.key.clone())))
    }

    /// The index of `role`, or of a slot of its device, `<role>.<slot>`.
    // spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
    pub fn index_of(&self, role: &str) -> Option<u32> {
        self.lock().slots.iter().position(|slot| slot.name == role).map(index)
    }

    /// Each entry now, then each new one.
    pub fn keys(&self) -> ItemStream<KeyEventOf> {
        let mut state = self.lock();
        let now: Vec<_> = state
            .slots
            .iter()
            .enumerate()
            .filter_map(|(at, slot)| Some(Ok(KeyEvent::Added { index: index(at), key: mount_name(&slot.name)? })))
            .collect();
        let (watcher, added) = mpsc::channel(KEY_EVENTS_MAX);
        if state.watchers.len() >= KEY_WATCHERS_MAX {
            state.watchers.remove(0);
        }
        state.watchers.push(watcher);
        Box::pin(futures_lite::StreamExt::chain(stream::iter(now), added))
    }
}

/// The session does not tell when the sources of the new `role`, or slot of its device, change: its follower did not start or is gone.
fn not_followed(role: &str) {
    logweaver_marks::warn!(name: "sources.role_not_followed", "a change of the sources of {role} is not told", role: str = role);
}

/// A slot of a device is not served: what is loaded in it cannot be reached.
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
fn slot_not_mounted(name: &str, error: &MountError) {
    logweaver_marks::warn!(
        name: "devices.slot_not_mounted",
        "the slot {slot} is not served: {error}",
        slot: str = name,
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

/// An entry's index from its position, which [ENTRIES_MAX] keeps small.
// spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
fn index(at: usize) -> u32 {
    u32::try_from(at).expect("ENTRIES_MAX keeps an index in u32")
}

/// The name of an entry as a mount name; `None` for one longer than a mount name takes.
fn mount_name(name: &str) -> Option<MountNameOwned> {
    MaxLen::new(name.to_owned()).ok().map(MountNameOwned)
}

fn no_device(at: u32) -> Error {
    Error::new(ErrorKind::BadIndex, format!("no device at index {at}"))
}
