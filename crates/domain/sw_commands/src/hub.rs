//! `hub`: the devices the WireWeaver hub finds, through the [HubPort], and the roles of `sw_devices` bound to them.
//!
//! The roles are behind a lock; the hub is asked with no lock held. Each read of the devices binds the roles again,
//! so a role finds its device when it comes back.

use crate::acting;
use crate::devices::{MountError, Seating};
use crate::lock::locked;
use crate::shared::Shared;
use std::sync::Arc;
use sw_api_types::{DEVICE_KEY_MAX, DeviceKeyOwned, LimitError, LookupError, PRODUCT_MAX, ROLE_MAX, RoleBindingOwned, RoleOwned};
use sw_devices::{Binding, Found, HubPort, PortError, Presence, Roles, RolesError, Wanted};
use sw_devices_api::{
    API_NAME_MAX, DEVICES_MAX, DeviceInfoOwned, DeviceState, FIRMWARE_MAX, HOLDER_MAX, HubError, LABEL_MAX, LOCATION_MAX, ROLES_MAX,
    SERIAL_MAX,
};
use sw_session_api::ChangeKind;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a hub command answers.
type Reply<T> = Result<T, CallError<HubError>>;

/// The session's roles, and the devices last found.
#[derive(Default)]
pub(crate) struct Bench {
    roles: Roles,
    found: Vec<Found>,
    /// The hub answered last; false before it did and once it went away.
    reached: bool,
}

impl Bench {
    /// What `hub.roles` shows of each role: its name, product, device and whether it is pinned.
    fn bindings(&self) -> Vec<(String, String, Option<String>, bool)> {
        let shown = |binding: &Binding| {
            let device = binding.device.as_ref().map(|bound| bound.key.clone());
            (binding.role.clone(), binding.product.clone(), device, binding.pin.is_some())
        };
        self.roles.bindings().iter().map(shown).collect()
    }

    /// What `hub.devices` shows of each device: the hub's findings, its label and its role.
    fn devices(&self) -> Vec<(Found, Option<String>, Option<String>)> {
        let shown = |found: &Found| {
            let label = self.roles.label(&found.key).map(str::to_owned);
            (found.clone(), label, self.roles.role_of(&found.key).map(str::to_owned))
        };
        self.found.iter().map(shown).collect()
    }
}

/// Runs `change` on the roles and devices, and notes what the hub area shows otherwise then. Each read of the devices
/// comes here, so only a difference is a change: a reader of the changes that reads the devices again gets no new one.
fn change<T>(shared: &Shared, change: impl FnOnce(&mut Bench) -> T) -> T {
    let (done, roles, devices) = {
        let mut bench = locked(&shared.roles);
        let (bindings, devices, reached) = (bench.bindings(), bench.devices(), bench.reached);
        let done = change(&mut bench);
        (done, bench.bindings() != bindings, bench.devices() != devices || bench.reached != reached)
    };
    if devices {
        shared.note(ChangeKind::Devices);
    }
    if roles {
        shared.note(ChangeKind::Roles);
    }
    done
}

/// Binds the session's roles to the devices `found`, and mounts the open ones under the roles they have then.
pub(crate) fn arrange(shared: &Arc<Shared>, found: &[Found]) -> Result<(), MountError> {
    let found = found.get(..DEVICES_MAX).unwrap_or(found);
    let seating = change(shared, |bench| {
        bench.roles.resolve(found);
        found.clone_into(&mut bench.found);
        bench.reached = true;
        Seating::of(&bench.roles)
    });
    seat(shared, &seating)
}

/// Notes that the hub went away, so a reader of the devices learns it; the roles keep their devices until it is back.
pub(crate) fn lost(shared: &Shared) {
    change(shared, |bench| bench.reached = false);
}

/// The roles a person named or pinned, as a layout keeps them.
pub(crate) fn named(shared: &Shared) -> Vec<Wanted> {
    locked(&shared.roles).roles.named()
}

/// Takes the roles `wanted` into the session, all or none; [rearrange] then binds them.
pub(crate) fn want(shared: &Shared, wanted: &[Wanted]) -> Result<(), RolesError> {
    change(shared, |bench| bench.roles.want(wanted))
}

/// Binds the roles to the devices last found again, and mounts the open ones under the roles they have then.
pub(crate) fn rearrange(shared: &Arc<Shared>) -> Result<(), MountError> {
    let found = locked(&shared.roles).found.clone();
    arrange(shared, &found)
}

/// Mounts the open devices under the roles of `seating`.
/// Views of a role read its slot on a change of the devices: one comes after each mount, also of a device the hub
/// told of as open before it was.
fn seat(shared: &Arc<Shared>, seating: &Seating) -> Result<(), MountError> {
    let seated = shared.devices.seat(seating, |role, backend| acting::around(backend, shared, role));
    crate::sources::follow(shared);
    if seated.as_ref().map_or(true, |changed| *changed) {
        shared.note(ChangeKind::Devices);
    }
    seated.map(drop)
}

/// The `hub` area, as [Commands](crate::Commands) serves it.
pub struct HubArea<'a> {
    shared: &'a Arc<Shared>,
}

impl<'a> HubArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Bench> {
        locked(&self.shared.roles)
    }

    /// The hub, or [HubError::NoHub] while the session has none.
    fn port(&self) -> Reply<Arc<dyn HubPort>> {
        locked(&self.shared.hub).clone().ok_or(CallError::Api(HubError::NoHub))
    }

    /// The devices the hub finds, with the roles bound to them again.
    async fn found(&self, port: &dyn HubPort) -> Reply<Vec<Found>> {
        let found = port.devices().await.map_err(port_error)?;
        if found.len() > DEVICES_MAX {
            return Err(limit(DEVICES_MAX));
        }
        arrange(self.shared, &found).map_err(mount_error)?;
        Ok(found)
    }

    /// The hub's key of the device bound to `role`, found afresh.
    async fn device_of(&self, port: &dyn HubPort, role: &str) -> Reply<String> {
        self.found(port).await?;
        let bench = self.state();
        let bound = bench.roles.device(role).map_err(roles_error)?;
        Ok(bound.key.clone())
    }

    fn device_info(roles: &Roles, found: Found) -> Reply<DeviceInfoOwned> {
        let label = roles.label(&found.key).map(fit::<LABEL_MAX>).transpose()?;
        let role = roles.role_of(&found.key).map(|role| fit::<ROLE_MAX>(role).map(RoleOwned)).transpose()?;
        Ok(DeviceInfoOwned {
            key: DeviceKeyOwned(fit::<DEVICE_KEY_MAX>(&found.key)?),
            product: fit::<PRODUCT_MAX>(&found.product)?,
            serial: fit::<SERIAL_MAX>(&found.serial)?,
            api: fit::<API_NAME_MAX>(found.api.as_deref().unwrap_or_default())?,
            state: state_of(found.presence),
            location: fit::<LOCATION_MAX>(found.location.as_deref().unwrap_or_default())?,
            label,
            role,
            firmware: found.firmware.as_deref().map(fit::<FIRMWARE_MAX>).transpose()?,
            route: found.route,
            holder: found.holder.as_deref().map(fit::<HOLDER_MAX>).transpose()?,
        })
    }
}

impl sw_devices_api::Hub for HubArea<'_> {
    async fn devices(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<DeviceInfoOwned>, DEVICES_MAX>> {
        let port = self.port()?;
        let found = self.found(port.as_ref()).await?;
        let bench = self.state();
        let devices = found.into_iter().map(|found| Self::device_info(&bench.roles, found)).collect::<Reply<Vec<_>>>()?;
        MaxLen::new(devices).map_err(|_| limit(DEVICES_MAX))
    }

    async fn roles(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<RoleBindingOwned>, ROLES_MAX>> {
        // The roles are the session's: without a hub they stand as last bound.
        if let Ok(port) = self.port() {
            match self.found(port.as_ref()).await {
                Ok(_) | Err(CallError::Api(HubError::NoHub)) => {}
                Err(e) => return Err(e),
            }
        }
        let bench = self.state();
        let bindings = bench.roles.bindings().iter().map(|binding| {
            let device = binding
                .device
                .as_ref()
                .map(|bound| fit::<DEVICE_KEY_MAX>(&bound.key).map(DeviceKeyOwned))
                .transpose()?;
            Ok(RoleBindingOwned {
                role: RoleOwned(fit::<ROLE_MAX>(&binding.role)?),
                product: fit::<PRODUCT_MAX>(&binding.product)?,
                device,
                pinned: binding.pin.is_some(),
            })
        });
        let bindings = bindings.collect::<Reply<Vec<_>>>()?;
        MaxLen::new(bindings).map_err(|_| limit(ROLES_MAX))
    }

    async fn bind(&self, _cx: &CallContext, role: RoleOwned, device: DeviceKeyOwned) -> Reply<()> {
        let port = self.port()?;
        let found = self.found(port.as_ref()).await?;
        let device = found.iter().find(|found| found.key == *device.0).ok_or(CallError::Api(HubError::UnknownDevice))?;
        let seating = change(self.shared, |bench| {
            bench.roles.bind(&role.0, device)?;
            Ok(Seating::of(&bench.roles))
        });
        let seating = seating.map_err(roles_error)?;
        Ok(seat(self.shared, &seating).map_err(mount_error)?)
    }

    async fn pin(&self, _cx: &CallContext, role: RoleOwned, pinned: bool) -> Reply<()> {
        change(self.shared, |bench| bench.roles.pin(&role.0, pinned)).map_err(roles_error)
    }

    async fn label(&self, _cx: &CallContext, device: DeviceKeyOwned, text: Option<MaxLen<String, LABEL_MAX>>) -> Reply<()> {
        let port = self.port()?;
        let found = self.found(port.as_ref()).await?;
        if !found.iter().any(|found| found.key == *device.0) {
            return Err(CallError::Api(HubError::UnknownDevice));
        }
        let label = text.map(MaxLen::into_inner);
        change(self.shared, |bench| bench.roles.set_label(&device.0, label)).map_err(roles_error)
    }

    async fn connect(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        let api = port.open(&key).await.map_err(port_error)?;
        self.shared.devices.open(&key, api);
        let seating = Seating::of(&self.state().roles);
        Ok(seat(self.shared, &seating).map_err(mount_error)?)
    }

    async fn disconnect(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        if self.shared.devices.close(&key) {
            self.shared.note(ChangeKind::Devices);
        }
        port.close(&key).await.map_err(port_error)
    }

    async fn identify(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        port.identify(&key).await.map_err(port_error)
    }

    async fn remove(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let seating = change(self.shared, |bench| bench.roles.remove(&role.0).map(|()| Seating::of(&bench.roles))).map_err(roles_error)?;
        Ok(seat(self.shared, &seating).map_err(mount_error)?)
    }
}

fn state_of(presence: Presence) -> DeviceState {
    match presence {
        Presence::Present => DeviceState::Present,
        Presence::Open => DeviceState::Open,
        Presence::Busy => DeviceState::Busy,
        Presence::Gone => DeviceState::Gone,
    }
}

/// `text` from the hub in a field of `N` bytes; longer is the hub breaking the contract.
fn fit<const N: usize>(text: &str) -> Reply<MaxLen<String, N>> {
    MaxLen::new(text.to_owned()).map_err(|_| Error::internal(format!("the hub sent a field longer than {N} bytes")).into())
}

fn mount_error(error: MountError) -> Error {
    Error::internal(error.to_string())
}

fn limit(max: usize) -> CallError<HubError> {
    let max = u32::try_from(max).expect("the limits of the hub area fit 32 bits");
    CallError::Api(HubError::Limit { limit: LimitError::TooMany { max } })
}

fn roles_error(error: RolesError) -> CallError<HubError> {
    match error {
        RolesError::BadRole => CallError::Api(HubError::BadRole),
        RolesError::UnknownRole => CallError::Api(HubError::Lookup { lookup: LookupError::UnknownRole }),
        RolesError::Unbound => CallError::Api(HubError::Unbound),
        RolesError::WrongProduct => CallError::Api(HubError::WrongProduct),
        RolesError::TooMany { max } => limit(max),
    }
}

fn port_error(error: PortError) -> CallError<HubError> {
    match error {
        PortError::NoHub => CallError::Api(HubError::NoHub),
        PortError::UnknownDevice => CallError::Api(HubError::UnknownDevice),
        PortError::Hub(e) => e.into(),
    }
}
