//! The firmware updates of the session, as every panel shows them alike: the latest release and how far each device of
//! the last update is (DEV-4), and the commands of the `firmware` area.

use egui::Context;
use sw_api::Caller;
use sw_api::sw_api_types::RoleOwned;
use sw_api::sw_firmware_api::{DeviceUpdateOwned, DeviceUseOwned, FirmwareStatusOwned, UPDATE_DEVICES_MAX, UpdateId};
use sw_api::sw_session_api::ChangeKind;
use sw_dfu::Latest;
use sw_panels::{Api, Changes, Failed, failed_read, following, run};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The command that writes firmware, as the question before it names it.
pub(crate) const UPDATE: &str = "firmware.update";

/// How long after a read the next one starts while an update runs or the latest release is looked up.
const STEP: Millis<u32> = Millis::new(200);
/// How long after a read that failed the next one starts.
const RETRY: Millis<u32> = Millis::new(1_000);

/// What the session tells of its firmware updates, read as they go on.
pub struct Firmwares {
    api: Api,
    feed: Feed<FirmwareStatusOwned, Failed, Changes>,
    status: Option<FirmwareStatusOwned>,
    /// Why the last read failed.
    failed: Option<String>,
}

impl Firmwares {
    /// The updates of the session of `api`, read from the first [Self::poll] on.
    pub fn new(api: Api) -> Self {
        Self {
            feed: following(api.clone(), |what| matches!(what, ChangeKind::Devices)),
            api,
            status: None,
            failed: None,
        }
    }

    /// Takes what the session told since the last frame. Once per frame; it never blocks.
    pub fn poll(&mut self, ctx: &Context) {
        let api = &self.api;
        for status in self.feed.poll(ctx, || read(api)).into_iter().flatten() {
            (self.status, self.failed) = (Some(status), None);
            if self.is_updating() || self.latest() == Latest::Asked {
                self.feed.read_within(ctx, STEP.into());
            }
        }
        if let Some(why) = failed_read(&mut self.feed, ctx, RETRY) {
            self.failed = Some(why);
        }
    }

    /// Whether the session told anything yet.
    pub fn is_read(&self) -> bool {
        self.status.is_some()
    }

    /// The latest release as far as the session knows it; [Latest::Asked] until it told anything.
    pub fn latest(&self) -> Latest {
        match (&self.status, &self.failed) {
            (Some(status), _) => Latest::of(&status.latest),
            (None, Some(why)) => Latest::Unknown(why.clone()),
            (None, None) => Latest::Asked,
        }
    }

    /// Why the session updates no device; `None` when it can, or did not tell yet.
    pub fn cannot(&self) -> Option<&str> {
        self.status.as_ref()?.cannot.as_ref().map(|why| why.as_str())
    }

    /// Whether an update runs, of any device.
    pub fn is_updating(&self) -> bool {
        self.status.as_ref().is_some_and(|status| status.is_updating)
    }

    /// The number of the last update; `None` before the first.
    pub fn last(&self) -> Option<UpdateId> {
        self.status.as_ref()?.last
    }

    /// The device of `role` in the last update; `None` when it was not in it.
    pub fn update_of(&self, role: &str) -> Option<&DeviceUpdateOwned> {
        self.status.as_ref()?.updates.iter().find(|update| update.role.0.as_str() == role)
    }
}

impl std::fmt::Debug for Firmwares {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { status, failed, .. } = self;
        f.debug_struct("Firmwares").field("status", status).field("failed", failed).finish_non_exhaustive()
    }
}

fn read(api: &Api) -> Promise<FirmwareStatusOwned, Failed> {
    run(api, Spec::read("firmware.status"), |caller| async move {
        Ok(caller.firmware().status(&caller.cx()).await?)
    })
}

/// Has the session look the latest release up; [Firmwares::latest] tells what it found.
///
/// # Errors
///
/// Why it does not.
pub async fn check(caller: &Caller) -> Result<(), Failed> {
    Ok(caller.firmware().check(&caller.cx()).await?)
}

/// What each device of `roles` records and drives now.
///
/// # Errors
///
/// Why the session does not tell.
pub async fn uses(caller: &Caller, roles: Vec<String>) -> Result<Vec<DeviceUseOwned>, Failed> {
    Ok(caller.firmware().uses(&caller.cx(), named(roles)?).await?.into_inner())
}

/// Starts the update of the devices of `roles` to the release `version`, one after another; with `anyway` also of those
/// that record or drive something.
///
/// # Errors
///
/// Why it does not start.
pub async fn update(caller: &Caller, roles: Vec<String>, version: String, anyway: bool) -> Result<UpdateId, Failed> {
    let version = MaxLen::new(version).map_err(|_too_long| Failed::new("the version is too long"))?;
    Ok(caller.firmware().update(&caller.cx(), named(roles)?, version, anyway).await?)
}

/// `roles` as a command takes them.
fn named(roles: Vec<String>) -> Result<MaxLen<Vec<RoleOwned>, UPDATE_DEVICES_MAX>, Failed> {
    let role = |role| Ok(RoleOwned(MaxLen::new(role).map_err(|_too_long| Failed::new("a role is too long"))?));
    let roles = roles.into_iter().map(role).collect::<Result<Vec<_>, Failed>>()?;
    MaxLen::new(roles).map_err(|_too_many| Failed::new(format!("at most {UPDATE_DEVICES_MAX} devices are updated at once")))
}
