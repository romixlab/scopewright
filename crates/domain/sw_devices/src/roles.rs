//! The session's roles, the devices bound to them, and the project's labels of devices.

use crate::client::{cut, plain, product_of};
use crate::port::{Found, Presence};
use core::fmt;
use std::collections::BTreeMap;
use sw_api::sw_api_types::{ROLE_MAX, role_is_valid};
use ww_si::Seq;
use ww_si::units::Event;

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
    /// The role: "pw0", also the device's mount name.
    pub role: String,
    /// The product the role takes: "portwright".
    pub product: String,
    /// The device bound now; `None` while no matching device is found.
    pub device: Option<Bound>,
    /// The serial the role is pinned to; `None` takes any device of the product.
    pub pin: Option<String>,
    /// Named when its device arrived, not by a person: another name a person gives the device replaces it.
    pub named_on_arrival: bool,
}

/// A role to take into the session as a layout names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The role: "bench-left".
    pub role: String,
    /// The product it takes: "portwright".
    pub product: String,
    /// The serial of the one device it takes; `None` takes any device of the product.
    pub pin: Option<String>,
}

/// Why a role or label could not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RolesError {
    /// The role name is not 1 to 32 ASCII letters, digits, '-' and '_'.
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
            Self::BadRole => f.write_str("a role is 1 to 32 ASCII letters, digits, '-' and '_'"),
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
    revision: Seq<Event, u64>,
}

impl Roles {
    /// The roles, in the order they were added.
    #[must_use]
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Rises each time the devices of the roles may have changed, so of two readings the later one is known.
    #[must_use]
    pub fn revision(&self) -> Seq<Event, u64> {
        self.revision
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

    /// Binds `role` to `device`, adding the role when it is new. The device leaves any other role, and one named on
    /// its arrival goes, so a new name is a rename; a pinned role moves its pin to the device.
    ///
    /// # Errors
    ///
    /// [RolesError::BadRole] for a name that is no role, [RolesError::WrongProduct] for a device of another product
    /// than the role takes, and [RolesError::TooMany] past [ROLES_MAX] roles.
    pub fn bind(&mut self, role: &str, device: &Found) -> Result<(), RolesError> {
        if !role_is_valid(role) {
            return Err(RolesError::BadRole);
        }
        let renamed = self.bindings.iter().position(|binding| {
            let bound = binding.device.as_ref().is_some_and(|bound| bound.key == device.key);
            bound && binding.named_on_arrival && binding.role != role
        });
        match self.bindings.iter().find(|binding| binding.role == role) {
            Some(binding) if binding.product != device.product => return Err(RolesError::WrongProduct),
            None if renamed.is_none() && self.bindings.len() >= ROLES_MAX => {
                return Err(RolesError::TooMany { max: ROLES_MAX });
            }
            Some(_) | None => {}
        }
        if let Some(renamed) = renamed {
            self.bindings.remove(renamed);
        }
        self.release(&device.key);
        let at = self.position_or_new(role, &device.product);
        let binding = &mut self.bindings[at];
        binding.device = Some(bound_to(device));
        binding.named_on_arrival = false;
        if binding.pin.is_some() {
            binding.pin = Some(device.serial.clone());
        }
        self.revision = self.revision.next();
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
        // A person who pins a role keeps its name too
        binding.named_on_arrival &= !pinned;
        Ok(())
    }

    /// The roles a person named or pinned, as a layout keeps them; those named on arrival come back by themselves.
    #[must_use]
    pub fn named(&self) -> Vec<Wanted> {
        let named = self.bindings.iter().filter(|binding| !binding.named_on_arrival);
        named
            .map(|binding| Wanted {
                role: binding.role.clone(),
                product: binding.product.clone(),
                pin: binding.pin.clone(),
            })
            .collect()
    }

    /// Takes each role of `wanted` with its product and pin, adding it when it is new; the others stay. A role that
    /// changes product or pin leaves its device until [Self::resolve] binds it again. All or none of `wanted`.
    ///
    /// # Errors
    ///
    /// [RolesError::BadRole] for a name that is no role, and [RolesError::TooMany] past [ROLES_MAX] roles.
    pub fn want(&mut self, wanted: &[Wanted]) -> Result<(), RolesError> {
        if !wanted.iter().all(|want| role_is_valid(&want.role)) {
            return Err(RolesError::BadRole);
        }
        let new: std::collections::BTreeSet<&str> =
            wanted.iter().map(|want| want.role.as_str()).filter(|role| self.binding(role).is_err()).collect();
        if self.bindings.len() + new.len() > ROLES_MAX {
            return Err(RolesError::TooMany { max: ROLES_MAX });
        }
        for want in wanted {
            let at = self.position_or_new(&want.role, &want.product);
            let binding = &mut self.bindings[at];
            let pin_kept = want
                .pin
                .as_ref()
                .is_none_or(|serial| binding.device.as_ref().is_some_and(|bound| &bound.serial == serial));
            if binding.product != want.product || !pin_kept {
                binding.device = None;
            }
            binding.product.clone_from(&want.product);
            binding.pin.clone_from(&want.pin);
            binding.named_on_arrival = false;
        }
        self.revision = self.revision.next();
        Ok(())
    }

    /// Takes `role` out of the session; its device, if any, keeps no role until [Self::resolve] sees it again.
    ///
    /// # Errors
    ///
    /// [RolesError::UnknownRole] for no role of that name.
    pub fn remove(&mut self, role: &str) -> Result<(), RolesError> {
        let at = self.bindings.iter().position(|binding| binding.role == role).ok_or(RolesError::UnknownRole)?;
        self.bindings.remove(at);
        self.revision = self.revision.next();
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
    /// its device while it stays, else to the first device of its product that no role has. A device left without a
    /// role gets a new one, the first free one of `arrival_names`. A device of no known product gets none,
    /// nor does any past [ROLES_MAX] roles. A role named on arrival goes once its device tells another product, so the
    /// device is named after that.
    pub fn resolve(&mut self, found: &[Found]) {
        self.resolve_keeping(found, &BTreeMap::new());
    }

    /// Binds as [Self::resolve] does, but each role of `kept` without a pin only to the device of its key: it stays
    /// without one while that is away, so the same device on another port arrives as a new one.
    pub fn resolve_keeping(&mut self, found: &[Found], kept: &BTreeMap<String, String>) {
        let here: Vec<&Found> = found.iter().filter(|device| device.presence != Presence::Gone).collect();
        self.drop_misnamed(&here);
        self.take_pinned(&here);
        self.take_kept(&here, kept);
        self.keep_or_take(&here, kept);
        for device in here {
            if self.role_of(&device.key).is_none() {
                self.name_arrival(device);
            }
        }
        self.revision = self.revision.next();
    }

    /// Drops each role named on arrival whose device tells another product now, as one does whose product shows only
    /// once it is connected.
    fn drop_misnamed(&mut self, here: &[&Found]) {
        self.bindings.retain(|binding| {
            let Some(bound) = binding.device.as_ref().filter(|_| binding.named_on_arrival) else {
                return true;
            };
            !here.iter().any(|device| device.key == bound.key && device.product != binding.product)
        });
    }

    /// Binds each pinned role to the device of its serial.
    fn take_pinned(&mut self, here: &[&Found]) {
        for binding in &mut self.bindings {
            let Some(serial) = &binding.pin else { continue };
            let device = here.iter().find(|d| d.product == binding.product && &d.serial == serial);
            binding.device = device.map(|device| bound_to(device));
        }
    }

    /// Binds each role of `kept` without a pin to the device of its key, unless a pinned role has that.
    fn take_kept(&mut self, here: &[&Found], kept: &BTreeMap<String, String>) {
        for at in 0..self.bindings.len() {
            let binding = &self.bindings[at];
            let Some(key) = kept.get(&binding.role).filter(|_| binding.pin.is_none()) else {
                continue;
            };
            let free = self.role_of(key).is_none_or(|role| role == binding.role);
            let device = here.iter().find(|device| free && &device.key == key);
            self.bindings[at].device = device.map(|device| bound_to(device));
        }
    }

    /// Leaves each other role without a pin its device while that stays, else binds it to a free one of its product.
    fn keep_or_take(&mut self, here: &[&Found], kept: &BTreeMap<String, String>) {
        for at in 0..self.bindings.len() {
            if self.bindings[at].pin.is_some() || kept.contains_key(&self.bindings[at].role) {
                continue;
            }
            let kept = self.bindings[at].device.as_ref().is_some_and(|bound| {
                let pinned_elsewhere = self.bindings.iter().any(|other| other.pin.is_some() && other.device.as_ref() == Some(bound));
                !pinned_elsewhere && here.iter().any(|d| d.key == bound.key)
            });
            if kept {
                continue;
            }
            let product = &self.bindings[at].product;
            let free = here.iter().find(|d| &d.product == product && self.role_of(&d.key).is_none());
            self.bindings[at].device = free.map(|device| bound_to(device));
        }
    }

    /// Gives `device` a new role, unless its product is unknown or [ROLES_MAX] roles are there.
    fn name_arrival(&mut self, device: &Found) {
        if self.bindings.len() >= ROLES_MAX {
            return;
        }
        // More names than there are roles, so one is free.
        let Some(role) = arrival_names(device).into_iter().find(|role| self.binding(role).is_err()) else {
            return;
        };
        self.bindings.push(Binding {
            role,
            product: device.product.clone(),
            device: Some(bound_to(device)),
            pin: None,
            named_on_arrival: true,
        });
    }

    /// Where `role` is, added for `product` when it is new.
    fn position_or_new(&mut self, role: &str, product: &str) -> usize {
        if let Some(at) = self.bindings.iter().position(|binding| binding.role == role) {
            return at;
        }
        self.bindings.push(Binding {
            role: role.to_owned(),
            product: product.to_owned(),
            device: None,
            pin: None,
            named_on_arrival: false,
        });
        self.bindings.len() - 1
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

fn bound_to(device: &Found) -> Bound {
    Bound { key: device.key.clone(), serial: device.serial.clone() }
}

/// The names `device` may get on arrival, best first and one more than there are roles; none when nothing names it.
///
/// - The short name its API declares, numbered from 0: "pw0", "pw1".
/// - Without one, its board: "b135b", the next one "b135b_2". Until the device told its board, the number in the name of
///   its API's crate: "b135" of `b135_api`.
/// - Else its product's name, numbered from 0: "thermometer0".
fn arrival_names(device: &Found) -> Vec<String> {
    /// The bytes of "_33".
    const ENDING_MAX: usize = 3;
    let name = |text: &str| Some(cut(&plain(text), ROLE_MAX - ENDING_MAX)).filter(|name| !name.is_empty());
    let numbered = |name: String| (0..=ROLES_MAX).map(|number| format!("{name}{number}")).collect();
    if let Some(short) = device.short_name.as_deref().and_then(name) {
        return numbered(short);
    }
    if let Some(board) = device.board.as_deref().or(api_board(device)).and_then(name) {
        let next = (2..=ROLES_MAX + 1).map(|number| format!("{board}_{number}"));
        return core::iter::once(board.clone()).chain(next).collect();
    }
    name(&device.product).map(numbered).unwrap_or_default()
}

/// The board number the crate of the API of `device` is named after; `None` for a crate named otherwise.
fn api_board(device: &Found) -> Option<&str> {
    let api = device.api.as_deref()?;
    let name = product_of(api.split_once('@').map_or(api, |(name, _)| name));
    name.ends_with(|c: char| c.is_ascii_digit()).then_some(name)
}
