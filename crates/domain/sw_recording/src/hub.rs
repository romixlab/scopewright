//! `hub`: the devices found through the [HubPort], by the WireWeaver hub and directly, and the roles of `sw_devices`
//! bound to them.
//!
//! The roles are behind a lock; the hub is asked with no lock held. Each read of the devices binds the roles again,
//! so a role finds its device when it comes back. The role of a recording keeps its device while that is away; a bind of
//! the same card on another port has a recording that waits go on with it (REC-19, `held`).

mod aside;
mod held;

pub use aside::{Aside, bound, is_final};
pub(crate) use held::{Hold, hold, kept};

use crate::host::RecordHost;
use crate::marks;
use held::Holds;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_actors::Bound;
use sw_api_types::{DEVICE_KEY_MAX, DeviceKeyOwned, LimitError, LookupError, PRODUCT_MAX, ROLE_MAX, RoleBindingOwned, RoleOwned};
use sw_capture::DeviceOrigin;
use sw_devices::{
    Binding, FirmwareMismatch, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Roles, RolesError, Serial, SlotModule, Sound,
    Sources, Wanted, slots_of,
};
use sw_devices_api::{
    API_NAME_MAX, BACKEND_MAX, DEVICES_MAX, DeviceInfoOwned, DeviceRoute, DeviceSourcesOwned, DeviceState, FIRMWARE_MAX, HOLDER_MAX,
    HubError, LABEL_MAX, LOCATION_MAX, MoveErrorOwned, REASON_MAX, ROLES_MAX, SERIAL_MAX, SerialPortsOwned, SoundCardsOwned,
};
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_session_host::mounts::{MountError, Seating};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use wire_weaver::slot::MountBackend;
use ww_api::prelude::MaxLen;

/// What a hub command answers.
type Reply<T> = Result<T, CallError<HubError>>;

/// The session's roles, and the devices last found.
#[derive(Default)]
pub struct Bench {
    roles: Roles,
    found: Vec<Found>,
    /// Where the devices were looked for last.
    sources: Sources,
    /// The devices were read last; false before they were and while they cannot be.
    reached: bool,
    /// The devices the recordings keep.
    holds: Holds,
    /// Why this app cannot talk to a device, by its key, as found when it was last connected; kept until it is opened
    /// or unplugged (DEV-36).
    mismatched: BTreeMap<String, FirmwareMismatch>,
    /// The keys of the devices that are kept out of the session ([Aside]).
    aside: BTreeSet<String>,
}

impl Bench {
    /// The first role of the bench, as `hub.roles` lists them.
    pub fn first_role(&self) -> Option<&str> {
        self.roles.bindings().first().map(|binding| binding.role.as_str())
    }

    /// What `hub.roles` shows of each role: its name, product, device and whether it is pinned.
    fn bindings(&self) -> Vec<(String, String, Option<String>, bool)> {
        let shown = |binding: &Binding| {
            let device = binding.device.as_ref().map(|bound| bound.key.clone());
            (binding.role.clone(), binding.product.clone(), device, binding.pin.is_some())
        };
        self.roles.bindings().iter().map(shown).collect()
    }

    /// Each role with the key of its device.
    fn bound(&self) -> Vec<Bound> {
        let bindings = self.roles.bindings().iter();
        bindings
            .map(|binding| (binding.role.clone(), binding.device.as_ref().map(|device| device.key.clone())))
            .collect()
    }

    /// The role of the device of `key`: the one bound to it, or the one a recording keeps for it while it is away.
    fn role_of(&self, key: &str) -> Option<&str> {
        let kept = || self.holds.role_of(key).filter(|role| self.roles.device(role).is_err());
        self.roles.role_of(key).or_else(kept)
    }

    /// Whether `key` is a device plugged in.
    pub(crate) fn is_present(&self, key: &str) -> bool {
        self.found.iter().any(|found| found.key == key && found.presence != Presence::Gone)
    }

    /// What `hub.devices` shows of each device: the hub's findings, its label, its role and why this app cannot talk
    /// to it.
    fn devices(&self) -> Vec<Listed> {
        let shown = |found: &Found| {
            let label = self.roles.label(&found.key).map(str::to_owned);
            let role = self.role_of(&found.key).map(str::to_owned);
            (found.clone(), label, role, self.mismatched.get(&found.key).copied())
        };
        self.found.iter().map(shown).collect()
    }
}

/// A device the hub found, its label, its role and why this app cannot talk to it.
pub type Listed = (Found, Option<String>, Option<String>, Option<FirmwareMismatch>);

/// The devices as they were found last.
pub fn devices<H: RecordHost>(process: &H) -> Vec<Listed> {
    locked(process.bench()).devices()
}

/// Gives the devices the names remembered of them (REC-22): `names` by the device's key.
#[cfg(not(target_arch = "wasm32"))]
pub fn name<H: RecordHost>(process: &H, names: Vec<(String, String)>) {
    change(process, |bench| {
        for (key, name) in names {
            // as many labels as remembered devices fit
            bench.roles.set_label(&key, Some(name)).ok();
        }
    });
}

/// Runs `change` on the roles and devices, and notes what the hub area shows otherwise then. Each read of the devices
/// comes here, so only a difference is a change: a reader of the changes that reads the devices again gets no new one.
fn change<T, H: RecordHost>(process: &H, change: impl FnOnce(&mut Bench) -> T) -> T {
    let (done, roles, devices, bound) = {
        let mut bench = locked(process.bench());
        let (bindings, devices, reached, sources) = (bench.bindings(), bench.devices(), bench.reached, bench.sources.clone());
        let before = bench.roles.revision();
        let done = change(&mut bench);
        let devices = bench.devices() != devices || bench.reached != reached || bench.sources != sources;
        let revision = bench.roles.revision();
        let bound = (revision != before).then(|| (bench.bound(), revision));
        (done, bench.bindings() != bindings, devices, bound)
    };
    // Before a device is mounted under another role: what was allowed on the one before does not reach it.
    if let Some((bound, revision)) = bound {
        process.actors().roles_are(&bound, revision);
    }
    if devices {
        process.note(ChangeKind::Devices);
    }
    if roles {
        process.note(ChangeKind::Roles);
    }
    done
}

/// Binds the session's roles to the devices of `listing`, and mounts the open ones under the roles they have then.
pub fn arrange<H: RecordHost>(process: &Arc<H>, listing: &Listing) -> Result<(), MountError> {
    let found = listing.found.get(..DEVICES_MAX).unwrap_or(&listing.found);
    let seating = change(&**process, |bench| {
        bench.roles.resolve_keeping(found, &bench.holds.kept());
        found.clone_into(&mut bench.found);
        listing.sources.clone_into(&mut bench.sources);
        bench.reached = true;
        // It may come back with other firmware.
        let mut mismatched = core::mem::take(&mut bench.mismatched);
        mismatched.retain(|key, _| bench.is_present(key));
        bench.mismatched = mismatched;
        Seating::of(&bench.roles)
    });
    seat(process, &seating)
}

/// Notes that the devices cannot be read, so a reader of them learns it; the roles keep their devices until they can.
pub fn lost<H: RecordHost>(process: &H) {
    change(process, |bench| bench.reached = false);
}

/// The roles a person named or pinned, as a layout keeps them.
pub fn named<H: RecordHost>(process: &H) -> Vec<Wanted> {
    locked(process.bench()).roles.named()
}

/// The device bound to `role` as it was last found: its product, serial, label, firmware, where it is plugged in and
/// how it is reached, for the tracks recorded from it (TL-274); `None` for a role bound to no device found.
pub(crate) fn origin<H: RecordHost>(process: &H, role: &str) -> Option<DeviceOrigin> {
    let bench = locked(process.bench());
    let key = &bench.roles.device(role).ok()?.key;
    let found = bench.found.iter().find(|found| &found.key == key)?;
    Some(DeviceOrigin {
        product: found.product.clone(),
        serial: found.serial.clone(),
        label: bench.roles.label(key).map(str::to_owned),
        firmware: found.firmware.clone(),
        location: found.location.clone(),
        route: found.route.and_then(route_name).map(str::to_owned),
    })
}

/// Takes the roles `wanted` into the session, all or none; [rearrange] then binds them.
pub fn want<H: RecordHost>(process: &H, wanted: &[Wanted]) -> Result<(), RolesError> {
    change(process, |bench| bench.roles.want(wanted))
}

/// Binds the roles to the devices last found again, and mounts the open ones under the roles they have then.
pub fn rearrange<H: RecordHost>(process: &Arc<H>) -> Result<(), MountError> {
    let listing = {
        let bench = locked(process.bench());
        Listing { found: bench.found.clone(), sources: bench.sources.clone() }
    };
    arrange(process, &listing)
}

/// Mounts the open devices under the roles of `seating`.
/// Views of a role read its slot on a change of the devices: one comes after each mount, also of a device the hub
/// told of as open before it was.
fn seat<H: RecordHost>(process: &Arc<H>, seating: &Seating) -> Result<(), MountError> {
    let seated = process.devices().seat(seating, |seated, backend| process.mounted(backend, seated));
    crate::sources::follow(process);
    if seated.as_ref().map_or(true, |changed| *changed) {
        process.note(ChangeKind::Devices);
    }
    seated.map(drop)
}

/// What a connection to the device of `key` gave, with what it tells of the firmware kept for the device's row: a
/// mismatch stays until a connection succeeds.
fn answered<T, H: RecordHost>(process: &H, key: &str, answer: Result<T, PortError>) -> Reply<T> {
    change(process, |bench| match &answer {
        Ok(_) => drop(bench.mismatched.remove(key)),
        Err(PortError::Mismatch(mismatch)) if bench.is_present(key) => {
            bench.mismatched.insert(key.to_owned(), *mismatch);
        }
        Err(_) => {}
    });
    answer.map_err(port_error)
}

/// Opens the device of `key` with its slots, for [seat] to mount.
async fn take_up<H: RecordHost>(process: &H, port: &dyn HubPort, key: &str) -> Reply<()> {
    aside::check(process, key)?;
    let api = answered(process, key, port.open(key).await)?;
    let mut slots: Vec<(String, Arc<dyn MountBackend>)> = Vec::new();
    for place in slots_of(&*api, &CallContext::local()).await.places {
        // the device works without a slot that cannot be followed
        match port.slot(key, &place.path).await {
            Ok(slot) => slots.push((place.name, Arc::new(SlotModule::new(slot)))),
            Err(error) => marks::slot_not_followed(&place.name, &error),
        }
    }
    process.devices().open(key, api, slots);
    Ok(())
}

/// Opens the device of `key` and mounts it under its role.
async fn open<H: RecordHost>(process: &Arc<H>, port: &dyn HubPort, key: &str) -> Reply<()> {
    take_up(&**process, port, key).await?;
    let seating = Seating::of(&locked(process.bench()).roles);
    Ok(seat(process, &seating).map_err(mount_error)?)
}

/// Reads the devices, so the one of `key` gets a role, and connects it.
pub async fn connect_found<H: RecordHost>(process: &Arc<H>, port: &dyn HubPort, key: &str) -> Reply<()> {
    let listing = port.devices().await.map_err(port_error)?;
    arrange(process, &listing).map_err(mount_error)?;
    open(process, port, key).await
}

/// The role the device of `key` is bound to.
pub fn role_of<H: RecordHost>(process: &H, key: &str) -> Option<String> {
    locked(process.bench()).roles.role_of(key).map(str::to_owned)
}

/// Takes `role` off the bench, and its device off its slot; does nothing for one that is gone.
pub fn forget<H: RecordHost>(process: &Arc<H>, role: &str) -> Result<(), MountError> {
    let seating = change(&**process, |bench| bench.roles.remove(role).ok().map(|()| Seating::of(&bench.roles)));
    seating.map_or(Ok(()), |seating| seat(process, &seating))
}

/// The `hub` area, as the app `H` serves it.
pub struct HubArea<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: RecordHost> HubArea<'a, H> {
    pub fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Bench> {
        locked(self.process.bench())
    }

    /// The hub, or [HubError::NoHub] while the session has none.
    fn port(&self) -> Reply<Arc<dyn HubPort>> {
        locked(self.process.hub()).clone().ok_or(CallError::Api(HubError::NoHub))
    }

    /// The devices found, with the roles bound to them again, and where they were looked for.
    async fn found(&self, port: &dyn HubPort) -> Reply<Listing> {
        let listing = port.devices().await.map_err(port_error)?;
        if listing.found.len() > DEVICES_MAX {
            return Err(limit(DEVICES_MAX));
        }
        arrange(self.process, &listing).map_err(mount_error)?;
        Ok(listing)
    }

    /// The hub's key of the device bound to `role`, found afresh.
    async fn device_of(&self, port: &dyn HubPort, role: &str) -> Reply<String> {
        self.found(port).await?;
        let bench = self.state();
        let bound = bench.roles.device(role).map_err(roles_error)?;
        Ok(bound.key.clone())
    }

    /// Readies `device` to go on with the recording of `role` that waits for the device of `missing`: it is open, as a
    /// recording goes on only with an open device, and set as that one was.
    async fn replace(&self, port: &dyn HubPort, role: &str, missing: &str, device: &Found) -> Reply<()> {
        if device.presence == Presence::Present {
            take_up(&**self.process, port, &device.key).await?;
        }
        if device.key != missing {
            held::set_alike(self.process, port, role, (missing, &device.key)).await;
        }
        Ok(())
    }

    fn device_info(bench: &Bench, found: Found) -> Reply<DeviceInfoOwned> {
        let mismatch = bench.mismatched.get(&found.key).copied();
        let label = bench.roles.label(&found.key).map(fit::<LABEL_MAX>).transpose()?;
        let role = bench.role_of(&found.key).map(|role| fit::<ROLE_MAX>(role).map(RoleOwned)).transpose()?;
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
            mismatch,
        })
    }
}

impl<H: RecordHost> sw_devices_api::Hub for HubArea<'_, H> {
    async fn devices(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<DeviceInfoOwned>, DEVICES_MAX>> {
        let port = self.port()?;
        let found = self.found(port.as_ref()).await?.found;
        let bench = self.state();
        let devices = found.into_iter().map(|found| Self::device_info(&bench, found)).collect::<Reply<Vec<_>>>()?;
        MaxLen::new(devices).map_err(|_| limit(DEVICES_MAX))
    }

    async fn sources(&self, _cx: &CallContext) -> Reply<DeviceSourcesOwned> {
        let port = self.port()?;
        let Sources { hub, usb, lan, in_process, rtt, discover, sound, serial } = self.found(port.as_ref()).await?.sources;
        let sound = match sound {
            Sound::Unsearched => SoundCardsOwned::Unsearched,
            Sound::Listed { backend, remote } => SoundCardsOwned::Listed { backend: fit::<BACKEND_MAX>(&backend)?, remote },
            Sound::Off(why) => SoundCardsOwned::Off { why: fit::<REASON_MAX>(&why)? },
            Sound::Denied => SoundCardsOwned::Denied,
        };
        Ok(DeviceSourcesOwned {
            hub,
            usb,
            lan,
            in_process,
            rtt,
            discover,
            sound,
            serial: serial_ports(serial)?,
        })
    }

    async fn discover(&self, _cx: &CallContext) -> Reply<()> {
        let port = self.port()?;
        port.discover().await.map_err(port_error)?;
        // The sources changed before the port's followers may hear of it.
        self.found(port.as_ref()).await.map(drop)
    }

    async fn roles(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<RoleBindingOwned>, ROLES_MAX>> {
        // The roles are the session's: while the devices cannot be read they stand as last bound.
        if let Ok(port) = self.port() {
            match self.found(port.as_ref()).await {
                Ok(_) | Err(CallError::Api(HubError::NoHub) | CallError::Unavailable(_)) => {}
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
        let found = self.found(port.as_ref()).await?.found;
        let device = found.iter().find(|found| found.key == *device.0).ok_or(CallError::Api(HubError::UnknownDevice))?;
        let missing = held::missing(&**self.process, &role.0, device);
        if let Some(missing) = &missing {
            self.replace(port.as_ref(), &role.0, missing, device).await?;
        }
        let seating = change(&**self.process, |bench| {
            bench.roles.bind(&role.0, device)?;
            if let Some(missing) = &missing {
                bench.take_label(missing, &device.key);
            }
            bench.holds.moved(&role.0, device);
            Ok(Seating::of(&bench.roles))
        });
        let seating = seating.map_err(roles_error)?;
        Ok(seat(self.process, &seating).map_err(mount_error)?)
    }

    async fn pin(&self, _cx: &CallContext, role: RoleOwned, pinned: bool) -> Reply<()> {
        change(&**self.process, |bench| bench.roles.pin(&role.0, pinned)).map_err(roles_error)
    }

    async fn label(&self, _cx: &CallContext, device: DeviceKeyOwned, text: Option<MaxLen<String, LABEL_MAX>>) -> Reply<()> {
        let port = self.port()?;
        let found = self.found(port.as_ref()).await?.found;
        if !found.iter().any(|found| found.key == *device.0) {
            return Err(CallError::Api(HubError::UnknownDevice));
        }
        let label = text.map(MaxLen::into_inner);
        change(&**self.process, |bench| bench.roles.set_label(&device.0, label.clone())).map_err(roles_error)?;
        // the name stays with the device, whatever the project (REC-22)
        let kept = self.process.keeper().keep(&device.0, move |input| input.name.clone_from(&label)).await;
        kept.map_err(|error| Error::unavailable(format!("named until the app closes, not kept: {error}")).into())
    }

    async fn connect(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        open(self.process, port.as_ref(), &key).await
    }

    async fn disconnect(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        aside::close(&**self.process, port.as_ref(), &key).await
    }

    async fn identify(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let port = self.port()?;
        let key = self.device_of(port.as_ref(), &role.0).await?;
        aside::check(&**self.process, &key)?;
        answered(&**self.process, &key, port.identify(&key).await)
    }

    async fn move_to(&self, _cx: &CallContext, role: RoleOwned, to: DeviceRoute) -> Result<(), CallError<MoveErrorOwned>> {
        if matches!(to, DeviceRoute::Unknown(_)) {
            return Err(CallError::Api(MoveErrorOwned::UnknownRoute));
        }
        let hub = |error: CallError<HubError>| error.map_api(|error| MoveErrorOwned::Hub { error });
        let port = self.port().map_err(hub)?;
        let key = self.device_of(port.as_ref(), &role.0).await.map_err(hub)?;
        aside::check(&**self.process, &key).map_err(hub)?;
        port.move_to(&key, to).await.map_err(move_error)
    }

    async fn remove(&self, _cx: &CallContext, role: RoleOwned) -> Reply<()> {
        let removed = change(&**self.process, |bench| bench.roles.remove(&role.0).map(|()| Seating::of(&bench.roles)));
        Ok(seat(self.process, &removed.map_err(roles_error)?).map_err(mount_error)?)
    }
}

/// How a device is reached, as a track's origin names it; `None` for a route of a later version.
fn route_name(route: DeviceRoute) -> Option<&'static str> {
    match route {
        DeviceRoute::Direct => Some("direct"),
        DeviceRoute::Hub => Some("hub"),
        DeviceRoute::Unknown(_) => None,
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

/// Whether the serial ports are listed, as the API tells it.
fn serial_ports(serial: Serial) -> Reply<SerialPortsOwned> {
    Ok(match serial {
        Serial::Unsearched => SerialPortsOwned::Unsearched,
        Serial::Listed => SerialPortsOwned::Listed,
        Serial::Off(why) => SerialPortsOwned::Off { why: fit::<REASON_MAX>(&why)? },
    })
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
        PortError::UnknownDevice => CallError::Api(HubError::UnknownDevice),
        PortError::Hub(e) => e.into(),
        PortError::Mismatch(mismatch) => CallError::Api(HubError::Mismatch { mismatch }),
        PortError::NoLan => CallError::Api(HubError::NoLan),
        PortError::LanStart(e) => Error::unavailable(e).into(),
        // Only a move answers these.
        e @ (PortError::NotOpen | PortError::Move { .. }) => Error::internal(e.to_string()).into(),
    }
}

/// A move the port refused, its reason cut to [REASON_MAX]: it comes from the hub or another program.
fn move_error(error: PortError) -> CallError<MoveErrorOwned> {
    let (refusal, reason) = match error {
        PortError::Move { refusal, reason } => (refusal, reason),
        PortError::NotOpen => return CallError::Api(MoveErrorOwned::NotOpen),
        PortError::UnknownDevice => return CallError::Api(MoveErrorOwned::Hub { error: HubError::UnknownDevice }),
        PortError::Mismatch(mismatch) => {
            return CallError::Api(MoveErrorOwned::Hub { error: HubError::Mismatch { mismatch } });
        }
        PortError::Hub(e) => return e.into(),
        e @ (PortError::NoLan | PortError::LanStart(_)) => return Error::internal(e.to_string()).into(),
    };
    let why = MaxLen::new(cut(&reason, REASON_MAX)).expect("a text cut to the limit fits it");
    CallError::Api(match refusal {
        MoveRefusal::InUse => MoveErrorOwned::InUse { programs: why },
        MoveRefusal::NoHub => MoveErrorOwned::NoHub { why },
        MoveRefusal::Stayed => MoveErrorOwned::Stayed { why },
        MoveRefusal::Lost => MoveErrorOwned::Lost { why },
    })
}

/// The start of `text`, at most `max` bytes, cut at a character boundary.
fn cut(text: &str, max: usize) -> String {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default().to_owned()
}
