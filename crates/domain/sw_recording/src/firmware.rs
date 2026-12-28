//! `firmware`: the latest firmware release and the update of devices to it, one after another (DEV-4).
//!
//! The update runs in the process, on no panel's behalf: [sw_dfu::Desk] holds how far it is. The app gives the updater
//! (`Commands::use_firmware_updater` of `sw_commands`); each device leaves the session while it works, as it opens its
//! own connection to it.

use crate::RecordHost;
use crate::hub::{self, Aside};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api::{Caller, ScopewrightDyn};
use sw_api_types::{RoleOwned, SessionTime};
use sw_dfu::told::{cut, in_use};
use sw_dfu::{Desk, FirmwareUpdater, Flash, Latest, Listed, Release, Target, Turn, version_text};
use sw_firmware_api::{DeviceUseOwned, FirmwareErrorOwned, FirmwareStatusOwned, UPDATE_DEVICES_MAX, UpdateId, VERSION_MAX};
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_tree::typed::Device;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, Source};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The command that writes firmware.
pub const UPDATING: &str = "firmware.update";

/// The name of the task that looks the latest release up.
const CHECK_TASK: &str = "sw-firmware-check";
/// The name of the task that updates the devices.
const UPDATE_TASK: &str = "sw-firmware-update";

/// Why a session without an updater updates nothing.
const NO_UPDATER: &str = if cfg!(target_arch = "wasm32") {
    sw_dfu::node::ELSEWHERE
} else {
    "This session has no part that updates firmware."
};

/// How often a device that runs its new firmware is tried to be connected again, at most.
const CONNECT_TRIES_MAX: Count<Item, u32> = Count::new(20);
/// The time between two tries: the port finds a device that came back within a few of them.
const CONNECT_AGAIN: Nanos<i64> = Nanos::new(500_000_000);

/// What a firmware command answers.
type FirmwareReply<T> = Result<T, CallError<FirmwareErrorOwned>>;

/// The roles a call names.
type Roles = MaxLen<Vec<RoleOwned>, UPDATE_DEVICES_MAX>;

/// What the updates of the devices need of the app that serves them.
pub trait FirmwareHost: Send + Sync {
    /// What the devices and their recordings need of it.
    type Process: RecordHost;

    /// The process whose devices are updated.
    fn process(&self) -> &Arc<Self::Process>;

    /// How far the updates are, and the app's updater.
    fn desk(&self) -> &Arc<Desk>;

    /// The command API behind its gate, on which a device is asked what it drives.
    fn served(&self) -> Arc<dyn ScopewrightDyn>;
}

/// The `firmware` area, as the app `C` serves it.
pub struct FirmwareArea<'a, C>(&'a C);

impl<'a, C: FirmwareHost> FirmwareArea<'a, C> {
    /// The area over the devices of `commands`.
    pub const fn new(commands: &'a C) -> Self {
        Self(commands)
    }

    fn desk(&self) -> &Arc<Desk> {
        self.0.desk()
    }

    fn updater(&self) -> FirmwareReply<Arc<dyn FirmwareUpdater>> {
        self.desk().updater().ok_or_else(|| Error::unavailable(NO_UPDATER).into())
    }

    /// The latest release, when it is `version`.
    fn release(&self, version: &str) -> FirmwareReply<Release> {
        match self.desk().latest() {
            Latest::Found(release) if version_text(&release.version) == version => Ok(release),
            Latest::Found(_) | Latest::Unasked | Latest::Asked | Latest::Unknown(_) => Err(CallError::Api(FirmwareErrorOwned::NotLatest)),
        }
    }

    /// The device to update under each of `roles`: the connected one, else the one that was it until its update broke.
    fn targets(&self, roles: &Roles) -> FirmwareReply<Vec<Target>> {
        named_once(roles)?;
        let target = |role: &RoleOwned| {
            let found = connected(&**self.0.process(), &role.0).or_else(|| self.desk().waiting(&role.0));
            found.ok_or_else(|| CallError::Api(FirmwareErrorOwned::NotConnected { role: role.clone() }))
        };
        roles.iter().map(target).collect()
    }

    /// What each device of `roles` is used for as this is asked, read as the caller of `cx`.
    async fn used(&self, cx: &CallContext, roles: &Roles) -> Vec<DeviceUseOwned> {
        let caller = Caller::in_context(self.0.served(), *cx);
        let mut used = Vec::with_capacity(roles.len());
        for role in roles.iter() {
            let (drives, untold) = match drives(&caller, &role.0).await {
                Ok(drives) => (drives, None),
                Err(why) => (Vec::new(), Some(cut(why.to_string()))),
            };
            let drives = drives.into_iter().take(sw_firmware_api::DRIVES_MAX).map(cut).collect();
            used.push(DeviceUseOwned {
                role: role.clone(),
                is_recorded: is_recorded(&**self.0.process(), &role.0),
                drives: MaxLen::new(drives).expect("no more were taken"),
                untold,
            });
        }
        used
    }
}

/// Checks that `roles` names at least one device, and each once.
fn named_once(roles: &Roles) -> FirmwareReply<()> {
    let once: BTreeSet<&str> = roles.iter().map(|role| role.0.as_str()).collect();
    if once.is_empty() || once.len() < roles.len() {
        return Err(CallError::Api(FirmwareErrorOwned::BadRoles));
    }
    Ok(())
}

/// The device connected under `role`; `None` for one that is not from the hub, which nothing here could close.
fn connected<H: RecordHost>(process: &H, role: &str) -> Option<Target> {
    let mounted = process.devices().index_of(role).and_then(|at| process.devices().seat_of(at))?.1.flatten()?;
    let found = hub::bound(process, role).filter(|found| found.key == mounted)?;
    Some(Target { role: role.to_owned(), serial: found.serial })
}

/// What the device connected under `role` drives; nothing for one that waits in its bootloader.
async fn drives(caller: &Caller, role: &str) -> Result<Vec<String>, Error> {
    match Device::reach(caller.clone(), role.to_owned()).await? {
        Some(device) => sw_portwright::driving::driven(&device).await,
        None => Ok(Vec::new()),
    }
}

/// Whether an open project records the device of `role`.
fn is_recorded<H: RecordHost>(process: &H, role: &str) -> bool {
    let mut sessions = process.sessions().into_iter();
    sessions.any(|session| crate::record::recorded(&*session).iter().any(|source| source.role.0.as_str() == role))
}

impl<C: FirmwareHost> sw_firmware_api::Firmware for FirmwareArea<'_, C> {
    async fn status(&self, _cx: &CallContext) -> FirmwareReply<FirmwareStatusOwned> {
        let cannot = self.desk().updater().is_none().then_some(NO_UPDATER);
        Ok(sw_dfu::told::status(self.desk(), cannot))
    }

    async fn uses(&self, cx: &CallContext, roles: Roles) -> FirmwareReply<MaxLen<Vec<DeviceUseOwned>, UPDATE_DEVICES_MAX>> {
        named_once(&roles)?;
        Ok(MaxLen::new(self.used(cx, &roles).await).expect("one for each role"))
    }

    async fn check(&self, _cx: &CallContext) -> FirmwareReply<()> {
        let updater = self.updater()?;
        if !self.desk().look() {
            return Ok(());
        }
        self.0.process().note(ChangeKind::Devices);
        let (process, desk) = (Arc::clone(self.0.process()), Arc::clone(self.desk()));
        let look = async move {
            desk.looked(updater.latest().await);
            // who shows the release reads it with the devices
            process.note(ChangeKind::Devices);
        };
        self.0.process().tasks().spawn(CHECK_TASK, Box::pin(look)).map_err(|error| {
            let why = format!("the check did not start: {error}");
            self.desk().looked(Err(why.clone().into()));
            Error::unavailable(why).into()
        })
    }

    async fn update(&self, cx: &CallContext, roles: Roles, version: MaxLen<String, VERSION_MAX>, anyway: bool) -> FirmwareReply<UpdateId> {
        let updater = self.updater()?;
        let release = self.release(&version)?;
        if self.desk().is_updating() {
            return Err(CallError::Api(FirmwareErrorOwned::Updating));
        }
        let targets = self.targets(&roles)?;
        if !anyway && let Some((role, what)) = self.used(cx, &roles).await.iter().find_map(|used| Some((used.role.clone(), in_use(used)?)))
        {
            return Err(CallError::Api(FirmwareErrorOwned::InUse { role, what: cut(what) }));
        }
        let turn = self.desk().begin(targets, release).ok_or(CallError::Api(FirmwareErrorOwned::Updating))?;
        let (id, process) = (turn.id(), Arc::clone(self.0.process()));
        let work = Updating { process, updater, turn, anyway };
        let started = self.0.process().tasks().spawn(UPDATE_TASK, Box::pin(work.run()));
        started.map_err(|error| Error::unavailable(format!("the update did not start: {error}")))?;
        self.0.process().note(ChangeKind::Devices);
        Ok(id)
    }
}

/// An update of devices, one after another.
struct Updating<H> {
    process: Arc<H>,
    updater: Arc<dyn FirmwareUpdater>,
    turn: Turn,
    /// Also those that record or drive something.
    anyway: bool,
}

impl<H: RecordHost> Updating<H> {
    /// Updates the devices in their order; the first failure leaves the rest as they are.
    async fn run(self) {
        for listed in self.turn.listed() {
            if !self.one(listed).await {
                break;
            }
        }
        let process = self.process;
        drop(self.turn);
        process.note(ChangeKind::Devices);
    }

    /// Updates the device `listed`, which leaves the session meanwhile; whether its new firmware runs.
    async fn one(&self, listed: &Listed) -> bool {
        let (role, serial) = (&listed.target.role, &listed.target.serial);
        // It may be recorded since the command looked, as the devices before it took their time.
        if !self.anyway && is_recorded(&*self.process, role) {
            self.turn.refuse(listed, "It is recorded since the update began: stop that first.".into());
            return false;
        }
        let Some(port) = locked(self.process.hub()).clone() else {
            self.turn.refuse(listed, "The session has no WireWeaver hub any more.".into());
            return false;
        };
        // One in its bootloader has no key: it left the session when its update broke.
        let key = hub::bound(&*self.process, role).filter(|found| found.serial == *serial).map(|found| found.key);
        let is_connected = connected(&*self.process, role).is_some_and(|target| target.serial == *serial);
        let aside = match key.as_ref().filter(|_| is_connected) {
            Some(key) => match Aside::take(&self.process, port.as_ref(), key).await {
                Ok(aside) => Some(aside),
                Err(why) => {
                    let why: Source = format!("Its connection did not close: {why}").into();
                    self.turn.refuse(listed, why);
                    return false;
                }
            },
            None => None,
        };
        let updated = self.turn.update(&*self.updater, listed).await;
        // One whose image is not whole waits in its bootloader: there is nothing to connect to.
        let is_back = updated.as_ref().map_or_else(|failure| failure.flash() != Flash::Partial, |()| true);
        if is_back && let Some(key) = key {
            self.connect(port.as_ref(), aside, &key).await;
        }
        updated.is_ok()
    }

    /// Connects the device of `key` again, which may still start.
    async fn connect(&self, port: &dyn sw_devices::HubPort, aside: Option<Aside<H>>, key: &str) {
        let mut answer = match aside {
            Some(aside) => aside.give_back(port).await,
            None => hub::connect_found(&self.process, port, key).await,
        };
        for _ in 1..CONNECT_TRIES_MAX.get() {
            match answer {
                Ok(()) => return,
                Err(error) if hub::is_final(&error) => return,
                Err(_) => {}
            }
            let again = SessionTime::new(Nanos::new(self.process.clock().now().raw() + CONNECT_AGAIN.get()));
            self.process.clock().sleep_until(again).await;
            answer = hub::connect_found(&self.process, port, key).await;
        }
    }
}

/// What the question of the call at `path` with `args` says after "It": which devices get which firmware, and what that ends. Every
/// other call says `otherwise`. `args` gives the arguments as text; `None` where they are not known whole.
pub fn says<'a, H: RecordHost>(process: &H, path: &str, args: impl FnOnce() -> Option<&'a str>, otherwise: String) -> String {
    if path != UPDATING {
        return otherwise;
    }
    let args = args().and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
    args.and_then(|args| {
        let roles: Vec<&str> = args.get("roles")?.as_array()?.iter().map(serde_json::Value::as_str).collect::<Option<_>>()?;
        let recorded: Vec<&str> = roles.iter().copied().filter(|role| is_recorded(process, role)).collect();
        Some(question(&roles, args.get("version")?.as_str()?, &recorded))
    })
    .unwrap_or(otherwise)
}

/// The question whether the devices of `roles` get the firmware `version`, of which those of `recorded` are recorded.
fn question(roles: &[&str], version: &str, recorded: &[&str]) -> String {
    let all = roles.join(", ");
    let leaves = match roles {
        [_] => "It leaves the session for about a minute, and what it powers or drives goes off.",
        _ => "One after the other leaves the session for about a minute, and what it powers or drives goes off.",
    };
    let cuts = match recorded {
        [] => String::new(),
        recorded => format!(" Recorded now: {}.", recorded.join(", ")),
    };
    format!("wants to write firmware {version} to {all}. {leaves}{cuts}")
}

#[cfg(test)]
mod tests {
    use super::question;

    #[test]
    fn a_question_names_the_devices_and_what_is_recorded() {
        let one = question(&["pw0"], "0.41.0", &[]);
        assert_eq!(
            one,
            "wants to write firmware 0.41.0 to pw0. It leaves the session for about a minute, and what it powers or drives goes off."
        );
        let two = question(&["pw0", "pw1"], "0.41.0", &["pw1"]);
        assert!(two.starts_with("wants to write firmware 0.41.0 to pw0, pw1. One after the other"), "{two}");
        assert!(two.ends_with(" Recorded now: pw1."), "{two}");
    }
}
