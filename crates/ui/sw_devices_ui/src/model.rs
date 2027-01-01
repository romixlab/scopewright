//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on the
//! window's connection, as the person at it.

use crate::first::place_of;
use crate::guard::Says;
use crate::sound;
use core::fmt;
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleBindingOwned, RoleOwned, WidgetRefOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceRoute, DeviceSourcesOwned, DeviceState, HubError, LABEL_MAX};
use sw_panels::{DEVICE_API, Failed, WidgetKind, open_widget, views_of, views_of_crate};
use sw_terminal_ask::TERMINAL;
use sw_tree::walk::trait_of;
use sw_tree::{Reached, TraitRef, walk};
use ve_theme::Tone;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;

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
    /// The kinds of the dedicated views each open device has no place for, by its hub's key: its firmware leaves the
    /// trait out; [TERMINAL] for one without a serial port. A device that is not open tells it only once it is connected.
    pub(crate) lacking: BTreeMap<String, Vec<&'static str>>,
    /// What the API of each open device says of itself, by its hub's key (DEV-38).
    pub(crate) says: BTreeMap<String, Says>,
}

impl Shown {
    /// Whether `device` is known to lack what the dedicated view `kind` shows.
    pub(crate) fn lacks(&self, device: &DeviceInfoOwned, kind: &str) -> bool {
        self.lacking.get(device.key.0.as_str()).is_some_and(|lacking| lacking.contains(&kind))
    }
}

/// The crate of the API `device` speaks: its `api` is the crate and the version, `eventfull_audio_in@0.4.0`.
pub(crate) fn api_crate(device: &DeviceInfoOwned) -> &str {
    let api = device.api.as_str();
    api.split_once('@').map_or(api, |(krate, _version)| krate)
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
    Connect {
        role: RoleOwned,
        /// Whether to open the dedicated view of its API's root trait too, unless the layout has one on the role. Not for
        /// a sound card: the Record panel shows its input (REC-20).
        opens_view: bool,
    },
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
    /// The dedicated view of this kind, on the first place of the role's device's API that has its trait.
    View(RoleOwned, &'static str),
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
            let says = says(&api, &devices).await;
            let lacking = lacking(&devices, &says);
            Ok::<_, CallError<HubError>>(Shown { devices, sources, roles, lacking, says })
        };
        match shown.await {
            Ok(shown) => Ok(Done::Read(Ok(shown))),
            Err(CallError::Api(HubError::NoHub)) => Ok(Done::Read(Err(Unread::NoHub))),
            Err(error) => Err(error.into()),
        }
    }
}

/// What the API of each open one of `devices` says. A device whose API cannot be read has none here: its buttons say
/// why once they are clicked. A sound card drives nothing and is not asked.
async fn says(api: &Caller, devices: &[DeviceInfoOwned]) -> BTreeMap<String, Says> {
    let mut said = BTreeMap::new();
    for device in devices.iter().filter(|device| device.state == DeviceState::Open && !sound::is_card(device)) {
        let Some(role) = &device.role else { continue };
        let Ok(Some(model)) = api_model(api, role).await else { continue };
        said.insert(device.key.0.as_str().to_owned(), Says::of(role, model));
    }
    said
}

/// The kinds each open one of `devices` lacks, of the dedicated views of its API's crate.
fn lacking(devices: &[DeviceInfoOwned], says: &BTreeMap<String, Says>) -> BTreeMap<String, Vec<&'static str>> {
    let mut lacking = BTreeMap::new();
    for device in devices {
        let key = device.key.0.as_str();
        let Some(says) = says.get(key) else { continue };
        let is_left_out = |kind: &&'static str| place_of(&says.model, kind) == Ok(None);
        let mut without: Vec<_> = views_of_crate(api_crate(device)).map(|view| view.kind).filter(is_left_out).collect();
        without.extend(lacks_serial_port(&says.model).then_some(TERMINAL));
        if !without.is_empty() {
            lacking.insert(key.to_owned(), without);
        }
    }
    lacking
}

/// Whether the API of `model` has no serial port, also none inside an array, whatever elements that has.
fn lacks_serial_port(model: &ApiBundleOwned) -> bool {
    let is_port = |name: &TraitRef| sw_terminal_ask::is_serial_port(&name.krate, &name.name);
    walk(model, &is_port, &|_array| Some(&[0])).is_ok_and(|found| found.open.is_empty())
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
            Command::Connect { role, opens_view } => {
                return Ok(Done::Sent { what, key, result: connect(&api, &cx, role, opens_view).await });
            }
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
/// Reconnect does (DEV-17): they would otherwise show "No device connected" until Reconnect was clicked.
async fn open(api: &Caller, cx: &CallContext, view: Open) -> Result<(), String> {
    match view {
        Open::Api(role) => {
            let role = connected(api, cx, role).await?;
            open_widget(api, DEVICE_API, role, "").await
        }
        Open::View(role, kind) => {
            let role = connected(api, cx, role).await?;
            let model = api_model(api, &role).await?;
            let model = model.ok_or_else(|| format!("{} does not describe its API", role.0.as_str()))?;
            match place_of(&model, kind)? {
                Some(path) => open_widget(api, kind, role, &path).await,
                None => Err(format!("{} does not have it: its firmware leaves it out", role.0.as_str())),
            }
        }
    }
}

/// The dedicated view of the root trait of the API of the device connected as `role`, as the generic view's "open
/// all" finds it (`sw_tree::walk`); `None` for an API without one or a device that answers no introspection.
async fn root_view(api: &Caller, role: &RoleOwned) -> Result<Option<&'static WidgetKind>, String> {
    let Some(model) = api_model(api, role).await? else {
        return Ok(None);
    };
    let root = trait_of(&model.root, &model).map_err(|e| e.to_string())?;
    Ok(views_of(&root.krate, &root.name).next())
}

/// The model of the API of the device connected as `role`; `None` for a device that answers no introspection.
pub(crate) async fn api_model(api: &Caller, role: &RoleOwned) -> Result<Option<Arc<ApiBundleOwned>>, String> {
    let reached = sw_tree::device::reach(api.clone(), role.0.as_str().to_owned()).await;
    match reached.map_err(|e| e.to_string())? {
        Reached::Up { model, .. } => Ok(model.map(|api| api.model)),
        Reached::Absent => Ok(None),
    }
}

/// Connects the device of `role`; the role it has then. A device whose product shows only once it is connected, such as
/// that of a browser page, is named anew after it.
pub(crate) async fn connected(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<RoleOwned, String> {
    let of_role = |device: &DeviceInfoOwned| device.role.as_ref() == Some(&role);
    let before = listed(api, cx).await?.into_iter().find(of_role);
    api.hub().connect(cx, role.clone()).await.map_err(|e| e.to_string())?;
    let Some(before) = before else { return Ok(role) };
    let now = listed(api, cx).await?.into_iter().find(|device| device.key == before.key);
    Ok(now.and_then(|device| device.role).unwrap_or(role))
}

pub(crate) async fn listed(api: &Caller, cx: &CallContext) -> Result<Vec<DeviceInfoOwned>, String> {
    Ok(api.hub().devices(cx).await.map_err(|e| e.to_string())?.into_inner())
}

/// Connects the device of `role` and, where the click `opens_view`, opens its dedicated view once (DEV-20).
async fn connect(api: &Caller, cx: &CallContext, role: RoleOwned, opens_view: bool) -> Result<(), String> {
    if !opens_view {
        return api.hub().connect(cx, role).await.map_err(|e| e.to_string());
    }
    let role = connected(api, cx, role).await?;
    open_view_once(api, cx, role).await
}

/// Opens the dedicated view of the whole device connected as `role`, unless the current layout has one on the role. A
/// device whose views each show a part of it, such as a dongle's meter, opens none: its row has a button for each.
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
