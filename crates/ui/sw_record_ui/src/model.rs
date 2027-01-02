//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on the
//! window's connection, as the person at it.

use crate::empty::Nothing;
use crate::laid::Slot;
use crate::refusals::Answer;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned, SourceRefOwned, TimeRange};
use sw_api::sw_capture_api::{CaptureError, CaptureState, RECORD_SOURCES_MAX, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState, HubError, SOUND_KEY_PREFIX};
use sw_api::sw_session_api::{
    ChangeKind, DiskLeftOwned, InputFormat, InputInfoOwned, InputMode, InputState, MissingSourcesOwned, RecordBlock, SourceInfoOwned,
    TakeLayoutOwned, WhenBack,
};
use sw_delay::is_track;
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
    /// The devices, and the parts of them, without inputs, as `session.sources.missing` tells them.
    pub(crate) missing: Vec<MissingSourcesOwned>,
    /// What each input told; a source without an entry has no level.
    pub(crate) inputs: BTreeMap<Key, InputInfoOwned>,
    /// Whether a tape records.
    pub(crate) state: CaptureState,
    /// The sources the session records now; empty while nothing records.
    pub(crate) recorded: BTreeSet<Key>,
    /// The tracks of how far an input is behind that record now (REC-26). They stand in the row of their input: neither
    /// [Self::sources] nor [Self::recorded] has them.
    pub(crate) delay_tracks: BTreeSet<Key>,
    /// The bytes free on the disk the session's data goes to; `None` where nobody tells.
    pub(crate) disk_left: Option<Count<Byte, u64>>,
    /// Why `disk_left` is `None`.
    pub(crate) disk_unread: Option<String>,
    /// The devices the hub lists; empty without a hub.
    pub(crate) listed: Vec<DeviceInfoOwned>,
    /// The device of each role, by it, also one that is away: [Self::keep_away].
    pub(crate) devices: BTreeMap<String, Device>,
    /// What stands in the way of sound cards, told while there is no input.
    pub(crate) nothing: Nothing,
}

impl Shown {
    /// Keeps what `before` knew of the devices that are away since, while the session lists their inputs: the hub may
    /// not list a device that is away, so its name and product would be lost.
    pub(crate) fn keep_away(&mut self, before: &Self) {
        for (role, device) in &before.devices {
            if self.sources.iter().any(|source| source.source.role.0.as_str() == role) {
                self.devices.entry(role.clone()).or_insert_with(|| device.clone());
            }
        }
    }

    /// Whether the session records an input of `role` now, or waits to.
    pub(crate) fn records_role(&self, role: &str) -> bool {
        let waits = |(key, input): (&Key, &InputInfoOwned)| key.role == role && input.state == InputState::Waiting;
        self.recorded.iter().any(|key| key.role == role) || self.inputs.iter().any(waits)
    }

    /// What `source` told as an input.
    pub(crate) fn input(&self, source: &SourceRefOwned) -> Option<&InputInfoOwned> {
        self.inputs.get(&Key::of(source))
    }

    /// Whether the session records `source` now.
    pub(crate) fn records(&self, source: &SourceRefOwned) -> bool {
        self.recorded.contains(&Key::of(source))
    }

    /// The inputs their devices list and do not have.
    pub(crate) fn lacking(&self) -> BTreeSet<Key> {
        let lacking = self.sources.iter().filter(|source| source.blocked == Some(RecordBlock::NotOnDevice));
        lacking.map(|source| Key::of(&source.source)).collect()
    }

    /// Whether the hub finds the device of `role`, and it is not open.
    pub(crate) fn is_closed(&self, role: &str) -> bool {
        self.stands(role) == Some(DeviceState::Present)
    }

    /// Whether the device of `role` is open.
    pub(crate) fn is_open(&self, role: &str) -> bool {
        self.stands(role) == Some(DeviceState::Open)
    }

    /// Where the hub says the device of `role` stands; `None` for one it does not list.
    fn stands(&self, role: &str) -> Option<DeviceState> {
        let is_bound = |device: &&DeviceInfoOwned| device.role.as_ref().is_some_and(|bound| bound.0.as_str() == role);
        self.listed.iter().find(is_bound).map(|device| device.state)
    }

    /// The name the person gave the device of `role`.
    pub(crate) fn label(&self, role: &str) -> Option<&str> {
        self.devices.get(role)?.label.as_deref()
    }

    /// What the device of `role` is called where the person gave it no name: a sound card and a camera by its own, others by `role`.
    pub(crate) fn unnamed<'a>(&'a self, role: &'a str) -> &'a str {
        self.devices
            .get(role)
            .filter(|device| device.is_card())
            .map(|device| device.product.as_str())
            .or_else(|| self.camera(role))
            .unwrap_or(role)
    }

    /// The name of the camera of `role`, which no hub lists.
    fn camera(&self, role: &str) -> Option<&str> {
        let is_it = |source: &&SourceInfoOwned| source.source.role.0.as_str() == role && crate::inputs::is_camera(&source.source);
        self.sources.iter().find(is_it).map(|source| source.name.as_str())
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
    /// The product's name; empty where the device tells none.
    pub(crate) product: String,
}

impl Device {
    fn of(info: &DeviceInfoOwned) -> Self {
        Self {
            key: info.key.0.as_str().to_owned(),
            label: info.label.as_ref().map(|label| label.as_str().to_owned()),
            product: info.product.as_str().to_owned(),
        }
    }

    /// Whether it is a sound card that tells its product, a name of its own: that of a measuring device is the same for
    /// each of its kind.
    fn is_card(&self) -> bool {
        self.key.starts_with(SOUND_KEY_PREFIX) && !self.product.is_empty()
    }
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
    /// Have the next recordings of this input use it so: alone or shared.
    SetMode(SourceRefOwned, InputMode),
    /// Ask this input for the rates and bits it takes.
    AskRates(SourceRefOwned),
    /// What happens when the device of this input comes back.
    WhenBack(SourceRefOwned, WhenBack),
    /// Try again to go on with the recording of this input, whose device is back.
    RecordOn(SourceRefOwned),
    /// Name the device of `role`; `None` removes the name.
    Name {
        /// The role of the device.
        role: String,
        /// The name.
        name: Option<String>,
    },
    /// Go on with the recording of `role`, whose device is away, from `device`: the same one on another port.
    UseAs {
        /// The role that waits.
        role: String,
        /// The device that takes its place.
        device: DeviceKeyOwned,
    },
    /// Show this span on the timeline.
    Show(TimeRange),
}

impl Ask {
    /// The command in words, for the notice of a failure: "Record 3 inputs"; the devices named as `shown` has them.
    // spirit-level: allow(function-complexity) one text per command, a split would scatter them
    pub(crate) fn words(&self, shown: Option<&Shown>) -> String {
        let called = |role: &str| shown.map_or(role, |shown| shown.called(role)).to_owned();
        match self {
            Self::Record(inputs) => counted("Record", inputs, called),
            Self::Stop(inputs) => {
                let every = || "Stop every input".to_owned();
                inputs.as_ref().map_or_else(every, |inputs| counted("Stop", inputs, called))
            }
            Self::LayOut(input, _) => format!("Lay out the tracks of {}", called(input.role.0.as_str())),
            Self::SetFormat(input, _) => format!("Set the rate and bits of {}", called(input.role.0.as_str())),
            Self::SetMode(input, _) => format!("Set how {} is used", called(input.role.0.as_str())),
            Self::AskRates(input) => format!("Ask {} for its rates", called(input.role.0.as_str())),
            Self::WhenBack(input, _) => format!("Set what happens when {} comes back", called(input.role.0.as_str())),
            Self::RecordOn(input) => format!("Record on from {}", called(input.role.0.as_str())),
            Self::Name { role, .. } => format!("Name {}", called(role)),
            Self::UseAs { role, .. } => format!("Use the device as {}", called(role)),
            Self::Show(_) => "Show it on the timeline".to_owned(),
        }
    }
}

/// What `verb` does to `inputs`: one by its device's name, as `called` tells it, several by their count.
fn counted(verb: &str, inputs: &[SourceRefOwned], called: impl Fn(&str) -> String) -> String {
    match inputs {
        [one] => format!("{verb} {}", called(one.role.0.as_str())),
        many => format!("{verb} {} inputs", many.len()),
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
        /// The input it was to record, where it was one alone.
        records: Option<Key>,
        /// What it came to.
        answer: Answer,
    },
}

/// Reads the sources, the capture state and the sources the session records.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let mut sources = api.session().sources().list(&cx).await?.into_inner();
        sources.retain(|source| !is_track(source.source.path.as_str()));
        let missing = api.session().sources().missing(&cx).await?.into_inner();
        let mut inputs = inputs(&api).await?;
        inputs.retain(|key, _| !is_track(&key.path));
        let state = api.capture().state(&cx).await?;
        let recorded = api.capture().recorded(&cx).await?.into_inner();
        let (delay_tracks, recorded) = recorded.iter().map(Key::of).partition(|key| is_track(&key.path));
        let (disk_left, disk_unread) = disk_left(&api).await?;
        let listed = devices(&api).await?;
        let of_role = |info: &DeviceInfoOwned| Some((info.role.as_ref()?.0.as_str().to_owned(), Device::of(info)));
        let devices = listed.iter().filter_map(of_role).collect();
        let nothing = nothing(&api).await?;
        Ok(Done::Read(Shown {
            sources,
            missing,
            inputs,
            state,
            recorded,
            delay_tracks,
            disk_left,
            disk_unread,
            listed,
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

/// The devices the hub lists; none from a session without a hub.
async fn devices(api: &Caller) -> Result<Vec<DeviceInfoOwned>, Failed> {
    match api.hub().devices(&api.cx()).await {
        Ok(devices) => Ok(devices.into_inner()),
        Err(CallError::Api(HubError::NoHub) | CallError::Unavailable(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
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
        let records = match &ask {
            Ask::Record(inputs) => <&[SourceRefOwned; 1]>::try_from(inputs.as_slice()).ok().map(|[input]| Key::of(input)),
            _ => None,
        };
        let answer = match ask {
            Ask::Record(inputs) => record(&api, inputs).await,
            Ask::Stop(inputs) => stop(&api, inputs).await.into(),
            Ask::Name { role, name } => self::name(&api, &role, name).await.into(),
            Ask::UseAs { role, device } => use_as(&api, role, device).await.into(),
            Ask::Show(range) => api.view().show(&api.cx(), range, None).await.map(drop).map_err(|e| e.to_string()).into(),
            ask => set(&api, ask).await.into(),
        };
        Ok(Done::Sent { what, laid, records, answer })
    }
}

/// Sends `ask`, one that sets something of an input.
async fn set(api: &Caller, ask: Ask) -> Result<(), String> {
    let (cx, session) = (api.cx(), api.session());
    let inputs = session.inputs();
    let set = match ask {
        Ask::LayOut(input, layout) => session.sources().lay_out(&cx, input, layout).await,
        Ask::SetFormat(input, format) => inputs.set_format(&cx, input, format).await,
        Ask::SetMode(input, mode) => inputs.set_mode(&cx, input, mode).await,
        Ask::AskRates(input) => inputs.ask_rates(&cx, input).await,
        Ask::WhenBack(input, then) => inputs.when_back(&cx, input, then).await,
        Ask::RecordOn(input) => inputs.record_on(&cx, input).await,
        Ask::Record(_) | Ask::Stop(_) | Ask::Name { .. } | Ask::UseAs { .. } | Ask::Show(_) => {
            return Err("it sets nothing of an input".to_owned());
        }
    };
    set.map_err(|e| e.to_string())
}

async fn record(api: &Caller, inputs: Vec<SourceRefOwned>) -> Answer {
    let asked = inputs.len();
    let sources = match bounded(inputs) {
        Ok(sources) => Some(sources),
        Err(why) => return Answer::Failed(why),
    };
    let spec = RecordSpecOwned { sources, onto: RecordOntoOwned::Gathering };
    match api.capture().record(&api.cx(), spec).await {
        Ok(started) if started.refused.is_empty() => Answer::Done,
        Ok(started) => Answer::Part { asked, refused: started.refused.into_inner() },
        // the recording they were to join was stopped while they opened
        Err(CallError::Api(RecordErrorOwned::Capture { error: CaptureError::NotRecording })) => Answer::Done,
        Err(CallError::Api(RecordErrorOwned::NoneOpened { refused })) => Answer::NoneOpened(refused.into_inner()),
        Err(error) => Answer::Failed(error.to_string()),
    }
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

/// Binds `role` to `device`, which has the recording that waits go on with it.
async fn use_as(api: &Caller, role: String, device: DeviceKeyOwned) -> Result<(), String> {
    let role = RoleOwned(MaxLen::new(role).map_err(|e| format!("the role is too long: {e}"))?);
    api.hub().bind(&api.cx(), role, device).await.map_err(|e| e.to_string())
}

/// `inputs` as one command takes them.
fn bounded(inputs: Vec<SourceRefOwned>) -> Result<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>, String> {
    MaxLen::new(inputs).map_err(|error| format!("at most {RECORD_SOURCES_MAX} inputs record at once: {error}"))
}
