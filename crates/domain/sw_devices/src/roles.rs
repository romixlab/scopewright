//! The session's roles, the devices bound to them, and the project's labels of devices.

use crate::port::{Found, Presence};
use core::fmt;
use std::collections::BTreeMap;
use sw_api::sw_api_types::role_is_valid;

/// Most roles of a session.
pub const ROLES_MAX: usize = sw_api::sw_devices_api::ROLES_MAX;
/// Most devices with a label.
pub const LABELS_MAX: usize = 256;

/// The device a role is bound to now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// The hub's key of it.
    pub key: String,
    /// Its serial number, which a pin keeps.
    pub serial: String,
}

/// A role and how it finds its device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The role: "PW-1", also the device's mount name.
    pub role: String,
    /// The product the role takes: "portwright".
    pub product: String,
    /// The device bound now; `None` while no matching device is found.
    pub device: Option<Bound>,
    /// The serial the role is pinned to; `None` takes any device of the product.
    pub pin: Option<String>,
}

/// Why a role or label could not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RolesError {
    /// The role name is not 1 to 32 ASCII letters, digits and '-'.
    BadRole,
    /// No role of that name.
    UnknownRole,
    /// No device is bound to the role.
    Unbound,
    /// The device is of another product than the role takes.
    WrongProduct,
    /// As many as fit.
    TooMany {
        /// The most there may be.
        max: usize,
    },
}

impl fmt::Display for RolesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRole => f.write_str("a role is 1 to 32 ASCII letters, digits and '-'"),
            Self::UnknownRole => f.write_str("no role of that name"),
            Self::Unbound => f.write_str("no device is bound to the role"),
            Self::WrongProduct => f.write_str("the device is of another product than the role takes"),
            Self::TooMany { max } => write!(f, "at most {max}"),
        }
    }
}

impl core::error::Error for RolesError {}

/// The session's roles and the project's labels of devices.
#[derive(Debug, Default, Clone)]
pub struct Roles {
    bindings: Vec<Binding>,
    labels: BTreeMap<String, String>,
}

impl Roles {
    /// The roles, in the order they were added.
    #[must_use]
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// The role bound to the device of `key`.
    #[must_use]
    pub fn role_of(&self, key: &str) -> Option<&str> {
        self.bindings
            .iter()
            .find(|binding| binding.device.as_ref().is_some_and(|bound| bound.key == key))
            .map(|binding| binding.role.as_str())
    }

    /// The project's label of the device of `key`.
    #[must_use]
    pub fn label(&self, key: &str) -> Option<&str> {
        self.labels.get(key).map(String::as_str)
    }

    /// The device bound to `role`.
    ///
    /// # Errors
    ///
    /// [RolesError::UnknownRole], and [RolesError::Unbound] while the role has no device.
    pub fn device(&self, role: &str) -> Result<&Bound, RolesError> {
        self.binding(role)?.device.as_ref().ok_or(RolesError::Unbound)
    }

    /// Binds `role` to `device`, adding the role when it is new. The device leaves any other role; a pinned role
    /// moves its pin to the device.
    ///
    /// # Errors
    ///
    /// [RolesError::BadRole] for a name that is no role, [RolesError::WrongProduct] for a device of another product
    /// than the role takes, and [RolesError::TooMany] past [ROLES_MAX] roles.
    pub fn bind(&mut self, role: &str, device: &Found) -> Result<(), RolesError> {
        if !role_is_valid(role) {
            return Err(RolesError::BadRole);
        }
        let at = match self.bindings.iter().position(|binding| binding.role == role) {
            Some(at) if self.bindings[at].product != device.product => return Err(RolesError::WrongProduct),
            Some(at) => at,
            None if self.bindings.len() >= ROLES_MAX => return Err(RolesError::TooMany { max: ROLES_MAX }),
            None => {
                let product = device.product.clone();
                self.bindings.push(Binding { role: role.to_owned(), product, device: None, pin: None });
                self.bindings.len() - 1
            }
        };
        self.release(&device.key);
        let binding = &mut self.bindings[at];
        binding.device = Some(Bound { key: device.key.clone(), serial: device.serial.clone() });
        if binding.pin.is_some() {
            binding.pin = Some(device.serial.clone());
        }
        Ok(())
    }

    /// Pins `role` to the serial of its device, or lets it take any device of its product.
    ///
    /// # Errors
    ///
    /// [RolesError::UnknownRole], and [RolesError::Unbound] for a pin while the role has no device.
    pub fn pin(&mut self, role: &str, pinned: bool) -> Result<(), RolesError> {
        let at = self.bindings.iter().position(|binding| binding.role == role).ok_or(RolesError::UnknownRole)?;
        let binding = &mut self.bindings[at];
        binding.pin = match (pinned, &binding.device) {
            (false, _) => None,
            (true, Some(bound)) => Some(bound.serial.clone()),
            (true, None) => return Err(RolesError::Unbound),
        };
        Ok(())
    }

    /// Sets the project's label of the device of `key`; `None` removes it.
    ///
    /// # Errors
    ///
    /// [RolesError::TooMany] past [LABELS_MAX] labelled devices.
    pub fn set_label(&mut self, key: &str, text: Option<String>) -> Result<(), RolesError> {
        match text {
            None => {
                self.labels.remove(key);
            }
            Some(text) => {
                if !self.labels.contains_key(key) && self.labels.len() >= LABELS_MAX {
                    return Err(RolesError::TooMany { max: LABELS_MAX });
                }
                self.labels.insert(key.to_owned(), text);
            }
        }
        Ok(())
    }

    /// Binds each role to a device of `found`: a pinned role to the device of its serial, then each other role to
    /// its device while it stays, else to the first device of its product that no role has.
    pub fn resolve(&mut self, found: &[Found]) {
        let here = |device: &&Found| device.presence != Presence::Gone;
        for binding in &mut self.bindings {
            let Some(serial) = &binding.pin else { continue };
            let device = found.iter().filter(here).find(|d| d.product == binding.product && &d.serial == serial);
            binding.device = device.map(|d| Bound { key: d.key.clone(), serial: d.serial.clone() });
        }
        for at in 0..self.bindings.len() {
            if self.bindings[at].pin.is_some() {
                continue;
            }
            let kept = self.bindings[at].device.as_ref().is_some_and(|bound| {
                let pinned_elsewhere = self.bindings.iter().any(|other| other.pin.is_some() && other.device.as_ref() == Some(bound));
                !pinned_elsewhere && found.iter().filter(here).any(|d| d.key == bound.key)
            });
            if kept {
                continue;
            }
            let product = &self.bindings[at].product;
            let free = found.iter().filter(here).find(|d| &d.product == product && self.role_of(&d.key).is_none());
            self.bindings[at].device = free.map(|d| Bound { key: d.key.clone(), serial: d.serial.clone() });
        }
    }

    fn binding(&self, role: &str) -> Result<&Binding, RolesError> {
        self.bindings.iter().find(|binding| binding.role == role).ok_or(RolesError::UnknownRole)
    }

    /// Takes the device of `key` from the role that has it.
    fn release(&mut self, key: &str) {
        for binding in &mut self.bindings {
            if binding.device.as_ref().is_some_and(|bound| bound.key == key) {
                binding.device = None;
            }
        }
    }
}
