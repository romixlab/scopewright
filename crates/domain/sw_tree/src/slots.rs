//! The mount slots of a device: where its API has them, and what is loaded in one (DEV-40).
//!
//! A slot holds an API the device loads at run time, such as a module of its firmware. [device_slots] walks the API for
//! them: a `mount!` has its own name, `hub`, and an element of a `mounts!` the name the device gives it, `ext.cast`. The
//! session serves each beside the device, under the device's role and this name.

use crate::hole::hole_of;
use core::fmt;
use sw_api::sw_api_types::role_is_valid;
use wire_weaver::ValidIndicesOwned;
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::ww_api::mount::{MountNameOwned, MountPresenceOwned};
use ww_self::keys::KEY;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned};
use ww_si::Count;
use ww_si::units::Item;

/// Most slots of one device the session reaches; the others are named in [DeviceSlots::left_out].
pub const SLOTS_MAX: usize = 16;

/// Longest name of a slot below its device, `ext.cast`, in bytes: with the device's role it fits a mount name.
pub const SLOT_NAME_MAX: usize = 31;

/// Most slots told as left out; [DeviceSlots::untold] counts the rest.
pub const LEFT_OUT_MAX: usize = 16;

/// Deepest level looked at for slots, the root being the first: an API that contains itself ends here.
const DEPTH_MAX: usize = 8;

/// Most levels of one API looked at for slots.
const LEVELS_MAX: usize = 1_024;

/// Most elements of one array of slots whose names are read.
const ELEMENTS_MAX: usize = SLOTS_MAX + LEFT_OUT_MAX;

/// Most bytes of an error of the device that are told.
const WHY_MAX: usize = 160;

/// Most bytes of the crate's name of a loaded API that are shown.
const CRATE_NAME_MAX: usize = 64;

/// Why a slot is left out whose name could not stand in a path.
const BAD_NAME: &str = "its name is empty, too long or has other signs than letters, digits, '-' and '_'";

/// A slot of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotPlace {
    /// Its name below the device: `hub`, `ext.cast`.
    pub name: String,
    /// The path of its level: item ids, an element's index after its array's id.
    pub path: Vec<u32>,
}

/// A slot of a device that the session does not reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotLeftOut {
    /// Its name as the device tells it, cut to [SLOT_NAME_MAX] bytes.
    pub name: String,
    /// Why it is not reached.
    pub why: String,
}

/// The slots of one device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceSlots {
    /// Those the session reaches, at most [SLOTS_MAX].
    pub places: Vec<SlotPlace>,
    /// Those it does not, at most [LEFT_OUT_MAX].
    pub left_out: Vec<SlotLeftOut>,
    /// How many more are left out and not told by name.
    pub untold: Count<Item, u64>,
}

impl DeviceSlots {
    fn miss(&mut self, name: &str, why: impl Into<String>) {
        if self.left_out.len() < LEFT_OUT_MAX {
            let name = cut(name, SLOT_NAME_MAX).to_owned();
            self.left_out.push(SlotLeftOut { name, why: why.into() });
        } else {
            self.untold = Count::new(self.untold.get().saturating_add(1));
        }
    }

    /// Takes the slot `name` at `path`, or tells why not.
    fn take(&mut self, name: String, path: Vec<u32>) {
        if name.len() > SLOT_NAME_MAX {
            self.miss(&name, format!("its name is longer than {SLOT_NAME_MAX} bytes"));
        } else if !name.split('.').all(role_is_valid) {
            self.miss(&name, BAD_NAME);
        } else if self.places.iter().any(|place| place.name == name) {
            self.miss(&name, "another slot has the same name");
        } else if self.places.len() >= SLOTS_MAX {
            self.miss(&name, format!("a device has at most {SLOTS_MAX} slots here"));
        } else {
            self.places.push(SlotPlace { name, path });
        }
    }
}

/// `text` up to `max` bytes.
fn cut(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// A level still to walk.
struct Level<'a> {
    level: &'a ApiLevelOwned,
    name: String,
    path: Vec<u32>,
    depth: usize,
    /// It is inside an element of an array: a slot there has no name of its own.
    in_array: bool,
}

/// `name` below `above`.
fn below(above: &str, name: &str) -> String {
    if above.is_empty() {
        name.to_owned()
    } else {
        format!("{above}.{name}")
    }
}

/// Finds the slots of the device that serves `api`. `read` reads a property of it by its path, and is asked only for the
/// names in an array of slots: a device without slots is asked nothing.
pub async fn device_slots<R, F>(api: &ApiBundleOwned, read: R) -> DeviceSlots
where
    R: Fn(Vec<u32>) -> F,
    F: Future<Output = Result<Vec<u8>, String>>,
{
    let mut found = DeviceSlots::default();
    if !has_slots(api) {
        return found;
    }
    let root = Level {
        level: &api.root,
        name: String::new(),
        path: Vec::new(),
        depth: 1,
        in_array: false,
    };
    let mut todo = vec![root];
    for _level in 0..LEVELS_MAX {
        let Some(at) = todo.pop() else { return found };
        for item in &at.level.items {
            match &item.kind {
                ApiItemKindOwned::Mount { .. } => slot(&read, (&at, item), &mut found).await,
                ApiItemKindOwned::Trait { .. } if at.depth < DEPTH_MAX => todo.extend(inner(api, &at, item)),
                _ => {}
            }
        }
    }
    if let Some(at) = todo.pop() {
        found.miss(&at.name, format!("the device's API has more than {LEVELS_MAX} levels"));
    }
    found
}

/// Whether any level of `api` has a slot.
fn has_slots(api: &ApiBundleOwned) -> bool {
    let is_slot = |item: &ApiItemOwned| matches!(item.kind, ApiItemKindOwned::Mount { .. });
    let traits = u32::try_from(api.traits.len()).unwrap_or(u32::MAX);
    api.root.items.iter().any(is_slot) || (0..traits).filter_map(|at| api.get_trait(at).ok()).any(|level| level.items.iter().any(is_slot))
}

/// The level of the trait `item` of `at`; `None` for one this app does not know.
fn inner<'a>(api: &'a ApiBundleOwned, at: &Level<'a>, item: &'a ApiItemOwned) -> Option<Level<'a>> {
    if hole_of(item, api).is_some() {
        return None;
    }
    let mut path = at.path.clone();
    path.push(item.id.0);
    Some(Level {
        level: item.get_as_level(api).ok()?,
        name: below(&at.name, &item.ident),
        path,
        depth: at.depth + 1,
        in_array: at.in_array || item.is_array(),
    })
}

/// Takes the slot `item` of the level `at`, or each slot of the array it is.
async fn slot<R, F>(read: &R, (at, item): (&Level<'_>, &ApiItemOwned), found: &mut DeviceSlots)
where
    R: Fn(Vec<u32>) -> F,
    F: Future<Output = Result<Vec<u8>, String>>,
{
    let name = below(&at.name, &item.ident);
    if at.in_array {
        return found.miss(&name, "it is inside an array, where a slot has no name of its own");
    }
    let mut path = at.path.clone();
    path.push(item.id.0);
    if !item.is_array() {
        return found.take(name, path);
    }
    let is_keys = |keys: &&ApiItemOwned| matches!(&keys.kind, ApiItemKindOwned::Keys { of, .. } if *of == item.id);
    let Some(keys) = at.level.items.iter().find(is_keys) else {
        return found.miss(&name, "the device's API gives its slots no names");
    };
    let keys = [at.path.as_slice(), &[keys.id.0, KEY]].concat();
    let indices = match read(path.clone()).await.and_then(|bytes| indices(&bytes)) {
        Ok(indices) => indices,
        Err(why) => return found.miss(&name, format!("the device did not tell which slots it has: {}", cut(&why, WHY_MAX))),
    };
    for index in indices.iter().take(ELEMENTS_MAX) {
        match read([keys.as_slice(), &[index]].concat()).await.and_then(|bytes| key(&bytes)) {
            Ok(key) if !role_is_valid(&key) => found.miss(&below(&name, &key), BAD_NAME),
            Ok(key) => found.take(below(&name, &key), [path.as_slice(), &[index]].concat()),
            Err(why) => {
                let why = format!("the device did not tell its name: {}", cut(&why, WHY_MAX));
                found.miss(&format!("{name}[{index}]"), why);
            }
        }
    }
    if indices.iter().nth(ELEMENTS_MAX).is_some() {
        found.miss(&name, format!("only its first {ELEMENTS_MAX} slots are looked at"));
    }
}

fn indices(bytes: &[u8]) -> Result<ValidIndicesOwned, String> {
    ValidIndicesOwned::from_ww_bytes_owned(bytes).map_err(|error| error.to_string())
}

/// The name of a slot as the device's answer `bytes` tells it.
fn key(bytes: &[u8]) -> Result<String, String> {
    let name = MountNameOwned::from_ww_bytes_owned(bytes).map_err(|error| error.to_string())?;
    Ok(name.0.into_inner())
}

/// The API loaded in a slot: its crate and version, and the hash that tells it from any other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// `crate x.y.z`, as the device tells, the crate's name cut to 64 bytes.
    name: String,
    hash: Vec<u8>,
}

impl Loaded {
    /// What `presence` says is loaded; `None` for an empty slot, or in a state of a later wire version.
    #[must_use]
    pub fn of(presence: &MountPresenceOwned) -> Option<Self> {
        let MountPresenceOwned::Up { api, hash, .. } = presence else {
            return None;
        };
        let version = &api.version;
        let krate = cut(&api.crate_id, CRATE_NAME_MAX);
        Some(Self {
            name: format!("{krate} {}.{}.{}", version.major.0, version.minor.0, version.patch.0),
            hash: hash.no_docs.hash.clone(),
        })
    }

    /// Tells this API from every other in the slot, as text.
    #[must_use]
    pub fn mark(&self) -> String {
        let hash: String = self.hash.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{}#{hash}", self.name)
    }
}

impl fmt::Display for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}
