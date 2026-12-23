//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on the
//! window's connection, as the person at it.

use core::fmt;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleBindingOwned, RoleOwned, WidgetRefOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceRoute, DeviceSourcesOwned, HubError, LABEL_MAX};
use sw_panels::{AUDIO_INPUT, DEVICE_API, Failed, WidgetKind, open_widget, views_of};
use sw_tree::Reached;
use sw_tree::walk::trait_of;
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
    pub(crate) sources: DeviceSourcesOwned,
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
    /// Open a role's device, and the dedicated view of its API's root trait unless the layout has one on the role.
    Connect(RoleOwned),
    /// Close a role's device.
    Disconnect(RoleOwned),
    /// Blink a role's device.
    Identify(RoleOwned),
    /// Move a role's open device between direct and the hub (DEV-9).
    Move(RoleOwned, DeviceRoute),
    /// Take a role out of the session.
    Remove(RoleOwned),
    /// Open a view of a role in the current layout.
    Open(Open),
    /// Start the search of the local network (DEV-18).
    Discover,
}

/// A view the panel opens on a role.
#[derive(Debug, Clone)]
pub(crate) enum Open {
    /// The generic view of the role's device (DEV-5).
    Api(RoleOwned),
    /// The dedicated view of the root trait of the role's device's API, such as a sound card's audio input panel.
    View(RoleOwned),
    /// The audio input panel, with or without its sound card (DEV-19).
    AudioInput(RoleOwned),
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
            Command::Connect(role) => return Ok(Done::Sent { what, key, result: connect(&api, &cx, role).await }),
            Command::Disconnect(role) => area.disconnect(&cx, role).await,
            Command::Identify(role) => area.identify(&cx, role).await,
            Command::Remove(role) => area.remove(&cx, role).await,
            Command::Discover => area.discover(&cx).await,
            Command::Move(role, to) => {
                let moved = area.move_to(&cx, role, to).await;
                return Ok(Done::Sent { what, key, result: moved.map_err(|e| e.to_string()) });
            }
            Command::Open(view) => return Ok(Done::Sent { what, key, result: open(&api, &cx, view).await }),
        };
        Ok(Done::Sent { what, key, result: result.map_err(|e| e.to_string()) })
    }
}

/// Opens `view` in the current layout. The generic and the dedicated view connect the device of their role first, as
/// Reconnect does (DEV-17): they would otherwise show "No device connected" until Reconnect was clicked. The audio
/// input panel of a role without a card opens as it is: it says itself what its role lacks.
async fn open(api: &Caller, cx: &CallContext, view: Open) -> Result<(), String> {
    match view {
        Open::Api(role) => {
            let role = connected(api, cx, role).await?;
            open_widget(api, DEVICE_API, role, "").await
        }
        Open::View(role) => {
            let role = connected(api, cx, role).await?;
            match root_view(api, &role).await? {
                Some(view) => open_widget(api, view.kind, role, "").await,
                None => Err(format!("the API of {} has no dedicated view", role.0.as_str())),
            }
        }
        Open::AudioInput(role) => open_widget(api, AUDIO_INPUT, role, "").await,
    }
}

/// The dedicated view of the root trait of the API of the device connected as `role`, as the generic view's "open
/// all" finds it (`sw_tree::walk`); `None` for an API without one or a device that answers no introspection.
async fn root_view(api: &Caller, role: &RoleOwned) -> Result<Option<&'static WidgetKind>, String> {
    let reached = sw_tree::device::reach(api.clone(), role.0.as_str().to_owned()).await;
    let Reached::Up { model: Some(model), .. } = reached.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let root = trait_of(&model.root, &model).map_err(|e| e.to_string())?;
    Ok(views_of(&root.krate, &root.name).next())
}

/// Connects the device of `role`; the role it has then. A device whose product shows only once it is connected, such as
/// that of a browser page, is named anew after it.
async fn connected(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<RoleOwned, String> {
    let of_role = |device: &DeviceInfoOwned| device.role.as_ref() == Some(&role);
    let before = listed(api, cx).await?.into_iter().find(of_role);
    api.hub().connect(cx, role.clone()).await.map_err(|e| e.to_string())?;
    let Some(before) = before else { return Ok(role) };
    let now = listed(api, cx).await?.into_iter().find(|device| device.key == before.key);
    Ok(now.and_then(|device| device.role).unwrap_or(role))
}

async fn listed(api: &Caller, cx: &CallContext) -> Result<Vec<DeviceInfoOwned>, String> {
    Ok(api.hub().devices(cx).await.map_err(|e| e.to_string())?.into_inner())
}

/// Connects the first device listed and opens its view: the dedicated one of its API, else the generic one.
pub(crate) async fn open_first(api: &Caller, cx: &CallContext) -> Result<(), String> {
    let role = listed(api, cx).await?.into_iter().find_map(|device| device.role);
    let role = connected(api, cx, role.ok_or("no device is listed")?).await?;
    let view = root_view(api, &role).await?.map_or(DEVICE_API, |view| view.kind);
    open_widget(api, view, role, "").await
}

/// Connects the device of `role` and opens its dedicated view once (DEV-20).
async fn connect(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<(), String> {
    let role = connected(api, cx, role).await?;
    open_view_once(api, cx, role).await
}

/// Opens the dedicated view of the device connected as `role`, unless the current layout has one on the role.
async fn open_view_once(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<(), String> {
    let Some(view) = root_view(api, &role).await? else {
        return Ok(());
    };
    let widgets = api.layouts().widgets(cx).await.map_err(|e| e.to_string())?.into_inner();
    let on_role = |widget: &WidgetRefOwned| sw_panels::device_source(widget.source.as_ref()).is_some_and(|on| on.role == role);
    if widgets.iter().any(|widget| widget.kind.as_str() == view.kind && on_role(widget)) {
        return Ok(());
    }
    open_widget(api, view.kind, role, "").await
}
