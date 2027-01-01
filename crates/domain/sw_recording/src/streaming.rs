//! What a source streams over: the device or the module behind it, the connection of that, and its streams. What the process
//! keeps of its sources is made of these, so nothing here asks the app that serves it.

use std::sync::Arc;
use std::sync::Weak;
use sw_devices::{DeviceStream, Feed, SoundInput};
use sw_tree::slots::Loaded;
use wire_weaver::by_path::ByPath;
use wire_weaver::slot::{MountBackend, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// The connection of a device, and which module of it: two in one slot share the connection of their device.
#[derive(Clone)]
pub(crate) struct Connection {
    /// Weak, so that an old one closes.
    backend: Weak<dyn MountBackend>,
    /// What tells the module in a slot from any other; `None` for the device itself.
    module: Option<Vec<u8>>,
}

impl Connection {
    /// The one of the device in `cell` now; `None` while there is none.
    pub(crate) fn of_device(cell: &MountCell) -> Option<Self> {
        let backend = std::sync::Arc::downgrade(&cell.backend()?);
        Some(Self { backend, module: None })
    }

    /// The one of the module in the slot `cell` now; `None` while nothing is loaded.
    pub(crate) fn of_module(cell: &MountCell) -> Option<Self> {
        let module = Some(module_mark(cell.presence())?);
        Some(Self { module, ..Self::of_device(cell)? })
    }

    /// Whether something still holds the connection.
    pub(crate) fn is_open(&self) -> bool {
        self.backend.strong_count() > 0
    }

    /// Whether `other` is the same one, of the same module.
    pub(crate) fn is(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.backend, &other.backend) && self.module == other.module
    }
}

impl Streaming {
    /// The connection of the device, or of its module, now; `None` for one that left.
    pub(crate) fn connection(&self) -> Option<Connection> {
        if self.module.is_none() {
            return Connection::of_device(&self.mount);
        }
        Connection::of_module(&self.mount).filter(|now| now.module.as_ref() == Some(&self.served))
    }
}

/// The module a source is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Module {
    /// The slot's name below its device: `hub`, `ext.cast`.
    pub(crate) slot: String,
    pub(crate) loaded: Loaded,
}

impl Module {
    /// Its crate and version, as its tracks name it.
    pub(crate) fn name(&self) -> String {
        self.loaded.to_string()
    }

    /// The slot as an entry of the devices: `box0.hub`.
    pub(crate) fn entry(&self, role: &str) -> String {
        format!("{role}.{}", self.slot)
    }
}

/// What tells the module `presence` says is loaded from any other; `None` for an empty slot.
pub(crate) fn module_mark(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    Loaded::of(&presence).map(|loaded| loaded.mark().into_bytes())
}

/// A device under a role with its streams, its converter with the channels, or a module in a slot of it. A role with several
/// is there several times.
pub struct Streaming {
    pub role: String,
    /// What answers at the paths of `streams` and `clock`.
    pub device: Arc<dyn ByPath>,
    /// The slot of the device, which tells when it leaves and comes back.
    pub(crate) mount: Arc<MountCell>,
    /// The hash of the API the device itself serves: for a converter another than `hash`; for a module its [module_mark].
    pub(crate) served: Vec<u8>,
    /// The module of the device these are the streams of; `None` for the device's own.
    pub(crate) module: Option<Module>,
    pub(crate) api: Arc<ApiBundleOwned>,
    /// The hash of `api`; empty when the device tells none.
    pub(crate) hash: Vec<u8>,
    pub streams: Vec<DeviceStream>,
    /// The path of the method that tells the device's time.
    pub(crate) clock: Option<Vec<u32>>,
    /// The endpoint of a sound card's input: its one stream is [SOUND_SOURCE].
    pub sound: Option<Arc<dyn SoundInput>>,
}

impl Streaming {
    /// The entry of the devices it is: the role, or for a module `<role>.<slot>`.
    pub(crate) fn entry(&self) -> String {
        self.module.as_ref().map_or_else(|| self.role.clone(), |module| module.entry(&self.role))
    }
}

/// The one source of a sound card's input: its samples.
pub const SOUND_SOURCE: &str = "samples";

/// The samples of a sound card's input, as its one stream.
pub(crate) fn samples() -> DeviceStream {
    DeviceStream {
        name: SOUND_SOURCE.to_owned(),
        path: Vec::new(),
        keys: Vec::new(),
        feed: Feed::Stream,
        series: true,
        blocked: None,
        arguments: Vec::new(),
    }
}
