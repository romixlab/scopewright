//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on the
//! window's connection, as the person at it.

use crate::empty::Nothing;
use crate::laid::Slot;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{SourceRefOwned, TimeRange};
use sw_api::sw_capture_api::{CaptureState, RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_devices_api::{HubError, SOUND_KEY_PREFIX};
use sw_api::sw_session_api::{ChangeKind, DiskLeftOwned, InputFormat, InputInfoOwned, SourceInfoOwned, TakeLayoutOwned, WhenBack};
use sw_panels::Failed;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// An input as the panel keeps it: its role and its path on the device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The role of its device.
    pub role: String,
    /// Its path on the device.
    pub path: String,
}

impl Key {
    /// The key of `source`.
    pub fn of(source: &SourceRefOwned) -> Self {
        Self {
            role: source.role.0.as_str().to_owned(),
            path: source.path.as_str().to_owned(),
        }
    }
}

/// One read of the inputs and the capture state.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The session's sources, as `session.sources.list` lists them.
    pub(crate) sources: Vec<SourceInfoOwned>,
    /// What each input told; a source without an entry has no level.
    pub(crate) inputs: BTreeMap<Key, InputInfoOwned>,
    /// Whether a tape records.
    pub(crate) state: CaptureState,
    /// The sources the session records now; empty while nothing records.
    pub(crate) recorded: BTreeSet<Key>,
    /// The bytes free on the disk the session's data goes to; `None` where nobody tells.
    pub(crate) disk_left: Option<Count<Byte, u64>>,
    /// Why `disk_left` is `None`.
    pub(crate) disk_unread: Option<String>,
    /// The devices bound to a role, by it; empty without a hub.
    pub(crate) devices: BTreeMap<String, Device>,
    /// What stands in the way of sound cards, told while there is no input.
    pub(crate) nothing: Nothing,
}

impl Shown {
    /// What `source` told as an input.
    pub(crate) fn input(&self, source: &SourceRefOwned) -> Option<&InputInfoOwned> {
        self.inputs.get(&Key::of(source))
    }

    /// Whether the session records `source` now.
    pub(crate) fn records(&self, source: &SourceRefOwned) -> bool {
        self.recorded.contains(&Key::of(source))
    }

    /// The name the person gave the device of `role`.
    pub(crate) fn label(&self, role: &str) -> Option<&str> {
        self.devices.get(role)?.label.as_deref()
    }

    /// What the device of `role` is called where the person gave it no name: a sound card by its own, others by `role`.
    pub(crate) fn unnamed<'a>(&'a self, role: &'a str) -> &'a str {
        self.devices.get(role).and_then(|device| device.product.as_deref()).unwrap_or(role)
    }

    /// What the device of `role` is called: by the person's name of it, else as [Self::unnamed].
    pub(crate) fn called<'a>(&'a self, role: &'a str) -> &'a str {
        self.label(role).unwrap_or_else(|| self.unnamed(role))
    }
}

/// A device of the session.
#[derive(Debug, Clone)]
pub(crate) struct Device {
    /// The stable key the hub knows it by.
    pub(crate) key: String,
    /// The person's name of it.
    pub(crate) label: Option<String>,
    /// The product's name, of a sound card alone: that of a measuring device is the same for each of its kind.
    pub(crate) product: Option<String>,
}

/// Whether `what` changed something the panel shows.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Sources | ChangeKind::Capture | ChangeKind::Devices | ChangeKind::Roles)
}

/// What the person asked of the panel: a command of the session.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Record these inputs: onto a new run, or joining the one that records.
    Record(Vec<SourceRefOwned>),
    /// Stop recording these inputs, or every one with `None`.
    Stop(Option<Vec<SourceRefOwned>>),
    /// Lay out the next recordings of this input on tracks.
    LayOut(SourceRefOwned, TakeLayoutOwned),
    /// Record this input at another rate and bits from the next recording on.
    SetFormat(SourceRefOwned, InputFormat),
    /// What happens when the device of this input comes back.
    WhenBack(SourceRefOwned, WhenBack),
    /// Name the device of `role`; `None` removes the name.
    Name {
        /// The role of the device.
        role: String,
        /// The name.
        name: Option<String>,
    },
    /// Show this span on the timeline.
    Show(TimeRange),
}

impl Ask {
    /// The command in words, for the notice of a failure: "Record 3 inputs"; the devices named as `shown` has them.
    pub(crate) fn words(&self, shown: Option<&Shown>) -> String {
        let called = |role: &str| shown.map_or(role, |shown| shown.called(role)).to_owned();
        let counted = |verb: &str, inputs: &[SourceRefOwned]| match inputs {
            [one] => format!("{verb} {}", called(one.role.0.as_str())),
            many => format!("{verb} {} inputs", many.len()),
        };
        match self {
            Self::Record(inputs) => counted("Record", inputs),
            Self::Stop(Some(inputs)) => counted("Stop", inputs),
            Self::Stop(None) => "Stop every input".to_owned(),
            Self::LayOut(input, _) => format!("Lay out the tracks of {}", called(input.role.0.as_str())),
            Self::SetFormat(input, _) => format!("Set the rate and bits of {}", called(input.role.0.as_str())),
            Self::WhenBack(input, _) => format!("Set what happens when {} comes back", called(input.role.0.as_str())),
            Self::Name { role, .. } => format!("Name {}", called(role)),
            Self::Show(_) => "Show it on the timeline".to_owned(),
        }
    }
}

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the inputs and the capture state.
    Read(Shown),
    /// A command ended; `what` says it in words for the notice.
    Sent {
        /// The command in words.
        what: String,
        /// What it set that the panel shows before the session's list has it.
        laid: Option<Slot>,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the sources, the capture state and the sources the session records.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let sources = api.session().sources().list(&cx).await?.into_inner();
        let inputs = inputs(&api).await?;
        let state = api.capture().state(&cx).await?;
        let recorded = api.capture().recorded(&cx).await?.into_inner().iter().map(Key::of).collect();
        let (disk_left, disk_unread) = disk_left(&api).await?;
        let devices = devices(&api).await?;
        let nothing = nothing(&api).await?;
        Ok(Done::Read(Shown {
            sources,
            inputs,
            state,
            recorded,
            disk_left,
            disk_unread,
            devices,
            nothing,
        }))
    }
}

/// What each input tells; empty from a session that describes none.
async fn inputs(api: &Caller) -> Result<BTreeMap<Key, InputInfoOwned>, Failed> {
    match api.session().inputs().list(&api.cx()).await {
        Ok(inputs) => Ok(inputs.into_inner().into_iter().map(|input| (Key::of(&input.source), input)).collect()),
        Err(CallError::Unavailable(_)) => Ok(BTreeMap::new()),
        Err(error) => Err(error.into()),
    }
}

/// The bytes free on the disk of the session's data, or why nobody tells them.
async fn disk_left(api: &Caller) -> Result<(Option<Count<Byte, u64>>, Option<String>), Failed> {
    match api.session().project().disk_left(&api.cx()).await {
        Ok(DiskLeftOwned::Free { free }) => Ok((Some(free), None)),
        Ok(DiskLeftOwned::Unread { why }) => Ok((None, Some(why.as_str().to_owned()))),
        Ok(DiskLeftOwned::Unknown(_)) => Ok((None, Some("the session's answer is of a newer version".to_owned()))),
        Err(error @ CallError::Unavailable(_)) => Ok((None, Some(error.to_string()))),
        Err(error) => Err(error.into()),
    }
}

/// The devices by role; empty from a session without a hub.
async fn devices(api: &Caller) -> Result<BTreeMap<String, Device>, Failed> {
    let devices = match api.hub().devices(&api.cx()).await {
        Ok(devices) => devices.into_inner(),
        Err(CallError::Api(HubError::NoHub) | CallError::Unavailable(_)) => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    let bound = devices.into_iter().filter_map(|info| {
        let is_card = info.key.0.starts_with(SOUND_KEY_PREFIX);
        let device = Device {
            key: info.key.0.as_str().to_owned(),
            label: info.label.map(|label| label.as_str().to_owned()),
            product: (is_card && !info.product.is_empty()).then(|| info.product.as_str().to_owned()),
        };
        Some((info.role?.0.as_str().to_owned(), device))
    });
    Ok(bound.collect())
}

/// What stands in the way of the sound cards; nothing known without a hub.
async fn nothing(api: &Caller) -> Result<Nothing, Failed> {
    match api.hub().sources(&api.cx()).await {
        Ok(sources) => Ok(Nothing::of(&sources.sound)),
        Err(CallError::Api(HubError::NoHub) | CallError::Unavailable(_)) => Ok(Nothing::default()),
        Err(error) => Err(error.into()),
    }
}

/// Sends `ask`, which is `what` in words.
pub(crate) fn send(api: Caller, what: String, ask: Ask) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let laid = Slot::of(&ask);
        let result = match ask {
            Ask::Record(inputs) => record(&api, inputs).await,
            Ask::Stop(inputs) => stop(&api, inputs).await,
            Ask::Name { role, name } => self::name(&api, &role, name).await,
            Ask::Show(range) => api.view().show(&api.cx(), range, None).await.map_err(|e| e.to_string()),
            ask => set(&api, ask).await,
        };
        Ok(Done::Sent { what, laid, result })
    }
}

/// Sends `ask`, one that sets something of an input.
async fn set(api: &Caller, ask: Ask) -> Result<(), String> {
    let (cx, session) = (api.cx(), api.session());
    let inputs = session.inputs();
    let set = match ask {
        Ask::LayOut(input, layout) => session.sources().lay_out(&cx, input, layout).await,
        Ask::SetFormat(input, format) => inputs.set_format(&cx, input, format).await,
        Ask::WhenBack(input, then) => inputs.when_back(&cx, input, then).await,
        Ask::Record(_) | Ask::Stop(_) | Ask::Name { .. } | Ask::Show(_) => return Err("it sets nothing of an input".to_owned()),
    };
    set.map_err(|e| e.to_string())
}

async fn record(api: &Caller, inputs: Vec<SourceRefOwned>) -> Result<(), String> {
    let sources = Some(bounded(inputs)?);
    let spec = RecordSpecOwned { sources, onto: RecordOntoOwned::Gathering };
    api.capture().record(&api.cx(), spec).await.map(|_tape| ()).map_err(|e| e.to_string())
}

async fn stop(api: &Caller, inputs: Option<Vec<SourceRefOwned>>) -> Result<(), String> {
    let sources = inputs.map(bounded).transpose()?;
    api.capture().stop(&api.cx(), sources).await.map(|_stopped| ()).map_err(|e| e.to_string())
}

/// Names the device bound to `role`, in the hub, where the Devices tool names it too.
async fn name(api: &Caller, role: &str, name: Option<String>) -> Result<(), String> {
    let cx = api.cx();
    let devices = api.hub().devices(&cx).await.map_err(|e| e.to_string())?.into_inner();
    let bound = devices
        .into_iter()
        .find(|device| device.role.as_ref().is_some_and(|bound| bound.0.as_str() == role));
    let device = bound.ok_or_else(|| format!("no device is bound to {role}"))?;
    let text = name.map(MaxLen::new).transpose().map_err(|e| format!("the name is too long: {e}"))?;
    api.hub().label(&cx, device.key, text).await.map_err(|e| e.to_string())
}

/// `inputs` as one command takes them.
fn bounded(inputs: Vec<SourceRefOwned>) -> Result<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>, String> {
    MaxLen::new(inputs).map_err(|error| format!("at most {RECORD_SOURCES_MAX} inputs record at once: {error}"))
}
