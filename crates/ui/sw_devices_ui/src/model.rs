//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on the
//! window's connection, as the person at it.

use core::fmt;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleBindingOwned, RoleOwned, SourceRefOwned, WidgetSourceOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceRoute, DeviceSources, HubError, LABEL_MAX};
use sw_panels::{DEVICE_API, Failed};
use ve_theme::Tone;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// A device label as the command takes it.
pub(crate) type Label = MaxLen<String, LABEL_MAX>;

/// One read of the hub area.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The devices found, in the order of their keys.
    pub(crate) devices: Vec<DeviceInfoOwned>,
    /// Where they were looked for.
    pub(crate) sources: DeviceSources,
    /// The session's roles, in the order they were added.
    pub(crate) roles: Vec<RoleBindingOwned>,
}

/// Why the devices were not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The session reaches no devices.
    NoHub,
    /// The read failed.
    Failed(String),
}

impl Unread {
    /// How its notice reads: a session without devices is a state, not a fault.
    pub(crate) fn tone(&self) -> Tone {
        match self {
            Self::NoHub => Tone::Warn,
            Self::Failed(_) => Tone::Crit,
        }
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHub => f.write_str("This session reaches no devices: it was opened without the device list."),
            Self::Failed(error) => write!(f, "The devices could not be read: {error}"),
        }
    }
}

/// A command of the hub area the panel sends.
#[derive(Debug, Clone)]
pub(crate) enum Command {
    /// Bind a role to a device.
    Bind(RoleOwned, DeviceKeyOwned),
    /// Keep a role for its device's serial number, or not.
    Pin(RoleOwned, bool),
    /// Set or remove a device's label.
    Label(DeviceKeyOwned, Option<Label>),
    /// Open a role's device.
    Connect(RoleOwned),
    /// Close a role's device.
    Disconnect(RoleOwned),
    /// Blink a role's device.
    Identify(RoleOwned),
    /// Move a role's open device between direct and the hub (DEV-9).
    Move(RoleOwned, DeviceRoute),
    /// Take a role out of the session.
    Remove(RoleOwned),
    /// Open the generic view of a role's device (DEV-5).
    OpenApi(RoleOwned),
    /// Start the search of the local network (DEV-18).
    Discover,
}

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the area, or the session's answer that it reaches no devices: [Unread::NoHub], never tried again.
    Read(Result<Shown, Unread>),
    /// A command ended.
    Sent {
        /// The command in words: "Connect pw0".
        what: String,
        /// The hub's key of the device it acted on.
        key: String,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the devices and the roles; fails with the other errors, so a transient one is tried again.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.hub();
        let shown = async {
            let devices = area.devices(&cx).await?.into_inner();
            let sources = area.sources(&cx).await?;
            let roles = area.roles(&cx).await?.into_inner();
            Ok::<_, CallError<HubError>>(Shown { devices, sources, roles })
        };
        match shown.await {
            Ok(shown) => Ok(Done::Read(Ok(shown))),
            Err(CallError::Api(HubError::NoHub)) => Ok(Done::Read(Err(Unread::NoHub))),
            Err(error) => Err(error.into()),
        }
    }
}

/// Sends `command`, said in words as `what`, to the device of `key`.
pub(crate) fn send(
    api: Caller,
    command: Command,
    what: String,
    key: String,
) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.hub();
        let result = match command {
            Command::Bind(role, device) => area.bind(&cx, role, device).await,
            Command::Pin(role, pinned) => area.pin(&cx, role, pinned).await,
            Command::Label(device, text) => area.label(&cx, device, text).await,
            Command::Connect(role) => area.connect(&cx, role).await,
            Command::Disconnect(role) => area.disconnect(&cx, role).await,
            Command::Identify(role) => area.identify(&cx, role).await,
            Command::Remove(role) => area.remove(&cx, role).await,
            Command::Discover => area.discover(&cx).await,
            Command::Move(role, to) => {
                let moved = area.move_to(&cx, role, to).await;
                return Ok(Done::Sent { what, key, result: moved.map_err(|e| e.to_string()) });
            }
            Command::OpenApi(role) => return Ok(Done::Sent { what, key, result: open_api(&api, &cx, role).await }),
        };
        Ok(Done::Sent { what, key, result: result.map_err(|e| e.to_string()) })
    }
}

/// Connects the device of `role`, as Reconnect does, then opens its generic view in the current layout (DEV-17): the
/// view would otherwise show "No device connected" until Reconnect was clicked.
async fn open_api(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<(), String> {
    api.hub().connect(cx, role.clone()).await.map_err(|e| e.to_string())?;
    let kind = MaxLen::new(DEVICE_API.to_owned()).map_err(|_too_long| format!("the kind {DEVICE_API} is too long"))?;
    let path = MaxLen::new(String::new()).map_err(|_too_long| "an empty path is too long".to_owned())?;
    let opened = api
        .layouts()
        .open_widget(cx, kind, Some(WidgetSourceOwned::Device(SourceRefOwned { role, path })))
        .await;
    opened.map(drop).map_err(|e| e.to_string())
}
