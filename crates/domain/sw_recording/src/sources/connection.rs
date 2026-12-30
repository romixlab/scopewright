//! What a source is reached over: a connection of its device, with the module of a slot it is of.

use super::Streaming;
use super::modules::module_mark;
use std::sync::Weak;
use wire_weaver::slot::{MountBackend, MountCell};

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
