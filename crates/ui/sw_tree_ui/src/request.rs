//! What the view asks of the session and what comes back. Each request goes through the session's commands by the
//! device's role, so it passes the gate as an agent's would; a view opens through `layouts.open_widget`.

use crate::state::{Answer, Op};
use futures_lite::{Stream, StreamExt as _, stream};
use std::future::Future;
use std::pin::Pin;
use sw_api::Caller;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, PolicyOwned, RoleOwned, SourceRefOwned, WidgetSourceOwned};
use sw_tree::Path;
use sw_tree::device::{self, DeviceError, Held, Reached, Target};
use sw_tree::slots::{DeviceSlots, device_slots};
use wire_weaver::by_path::{PathAnswer, PathOp, Written};
use wire_weaver::call::{Error, item_source};
use wire_weaver::observe::{ObserveMode, ObserveProperty, Observed};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Micros};

/// A request on its way, with what it gives once answered.
pub(crate) type Pending = Pin<Box<dyn Future<Output = Done> + Send>>;

/// A dedicated view to open: its kind on the place of the device's API named `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Opening {
    pub(crate) kind: &'static str,
    /// The place by name: "bank[0]".
    pub(crate) path: String,
}

/// What the drawing of one frame asks for.
#[derive(Debug)]
pub(crate) enum Ask {
    /// The valid indices of the array at the path.
    Indices(Path),
    /// A call, a read, a write or a send at `path`, with its bytes.
    Request { path: Path, op: Op, bytes: Vec<u8> },
    /// Opens the stream at `path`, with the bytes of its arguments, and watches it.
    Watch { path: Path, args: Vec<u8> },
    /// Observes the property at the path and watches its values.
    Observe(Path),
    /// Stops watching the stream or property at the path.
    Stop(Path),
    /// Opens these dedicated views.
    Views(Vec<Opening>),
    /// Opens a terminal on the serial port of this name in the API, "uart\[0\]" (UART-5).
    Terminal(String),
    /// Opens a dedicated view for every place of a known trait, reading the arrays on the way first.
    OpenAll,
    /// Answers the person's question of a held call: run it once, or cancel it.
    Answer { approval: ApprovalId, run: bool },
    /// Puts this policy in force: the header's switch changed the person's rule.
    Policy(PolicyOwned),
    /// Opens (`open`) or folds the trait at `at`, the root for the whole tree, and every trait below it.
    Fold { at: Path, open: bool },
}

/// Why the device did not do a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// In words.
    pub(crate) why: String,
    /// The device has another API than the one the request was built for: the view reads it anew.
    pub(crate) is_changed: bool,
}

impl From<DeviceError> for Refusal {
    fn from(error: DeviceError) -> Self {
        Self { why: error.to_string(), is_changed: error.is_changed() }
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self { why, is_changed: false }
    }
}

/// What a finished request gave.
pub(crate) enum Done {
    /// The device under the role, and its slots.
    Reached(Result<(Reached, DeviceSlots), String>),
    /// The valid indices of the array at `path`, asked for by the request `ticket`.
    Indices {
        path: Path,
        ticket: u64,
        result: Result<Vec<u32>, Refusal>,
    },
    /// The answer to the request `ticket` at `path`.
    Answer {
        path: Path,
        ticket: u64,
        answer: Result<Answer, Refusal>,
    },
    /// Every view asked for opened, or why one did not.
    Views(Result<(), String>),
    /// The device of the role was connected, or why not.
    Connected(Result<(), String>),
    /// The person's questions still open and the policy in force.
    Asked(Result<(Vec<ApprovalOwned>, PolicyOwned), String>),
    /// An answer or a policy was given, or why not.
    Given(Result<(), String>),
}

/// The person's questions still open, and the policy in force.
pub(crate) fn asked(api: Caller) -> Pending {
    Box::pin(async move {
        let cx = api.cx();
        let actors = api.actors();
        let read = async {
            let me = actors.me(&cx).await.map_err(|error| error.to_string())?;
            let filter = ApprovalFilter { actor: Some(me.id), pending: true };
            let open = actors.approvals(&cx, filter).await.map_err(|error| error.to_string())?;
            let policy = actors.policy(&cx).await.map_err(|error| error.to_string())?;
            Ok((open.into_inner(), policy))
        };
        Done::Asked(read.await)
    })
}

/// Answers the question `approval`: run the call once, or refuse it as cancelled.
pub(crate) fn answer(api: Caller, approval: ApprovalId, run: bool) -> Pending {
    let answer = if run {
        AnswerOwned::Once
    } else {
        AnswerOwned::Refuse {
            why: MaxLen::new("cancelled in the device's view".to_owned()).expect("short"),
        }
    };
    Box::pin(async move { Done::Given(api.actors().answer(&api.cx(), approval, answer).await.map_err(|error| error.to_string())) })
}

/// Puts `policy` in force.
pub(crate) fn set_policy(api: Caller, policy: PolicyOwned) -> Pending {
    Box::pin(async move { Done::Given(api.actors().set_policy(&api.cx(), policy).await.map_err(|error| error.to_string())) })
}

/// Reads which device is under `role`, and where its slots are.
pub(crate) async fn reach(api: Caller, role: String) -> Done {
    let reached = match device::reach(api.clone(), role.clone()).await {
        Ok(reached) => reached,
        Err(error) => return Done::Reached(Err(error.to_string())),
    };
    let slots = match &reached {
        Reached::Up { model: Some(tagged), .. } => {
            let read = |path: Vec<u32>| {
                let (api, to) = (api.clone(), Target::new(role.as_str(), tagged));
                async move {
                    let answer = device::request(api, to, path, PathOp::Read).await.map_err(|error| error.to_string())?;
                    answer.into_bytes().map_err(|error| error.to_string())
                }
            };
            device_slots(&tagged.model, read).await
        }
        Reached::Up { model: None, .. } | Reached::Absent => DeviceSlots::default(),
    };
    Done::Reached(Ok((reached, slots)))
}

/// Follows the slot of a device at `role`, `<role>.<slot>`; the last item says why it cannot be followed.
pub(crate) fn slot(api: Caller, role: String) -> impl Stream<Item = Result<Held, String>> + Send + use<> {
    stream::once_future(device::follow_slot(api, role)).flat_map(|followed| match followed {
        Ok(changes) => changes.map(|change| change.map_err(|error| error.to_string())).boxed(),
        Err(why) => stream::once(Err(why.to_string())).boxed(),
    })
}

/// Reads the valid indices of the array at `path`.
pub(crate) fn indices(api: Caller, to: Target, path: Path, ticket: u64) -> Pending {
    Box::pin(async move {
        let result = device::indices(api, to, path.wire()).await.map_err(Refusal::from);
        Done::Indices { path, ticket, result }
    })
}

/// Does `op` at `path` with `bytes`: the arguments, the value written or the item sent.
pub(crate) fn request(api: Caller, to: Target, path: Path, op: Op, bytes: Vec<u8>, ticket: u64) -> Pending {
    let writes = op == Op::Write;
    let op = match op {
        Op::Call => PathOp::Call(bytes),
        Op::Read => PathOp::Read,
        Op::Write => PathOp::Write(bytes),
        Op::Send => PathOp::Sink(item_source(futures_lite::stream::once(bytes))),
    };
    Box::pin(async move {
        let answer = device::request(api, to, path.wire(), op).await.map_err(Refusal::from);
        let answer = answer.and_then(|answer| answered(answer, writes).map_err(|error| Refusal::from(error.to_string())));
        Done::Answer { path, ticket, answer }
    })
}

/// What the device's `answer` says; `writes` when it is one to a write, which the device may refuse.
fn answered(answer: PathAnswer, writes: bool) -> Result<Answer, Error> {
    if !writes {
        return answer.into_bytes().map(Answer::Bytes);
    }
    Ok(match answer.into_written()? {
        Written::Done => Answer::Bytes(Vec::new()),
        Written::Refused(bytes) => Answer::Refused(bytes),
    })
}

/// What a watched stream gives.
pub(crate) enum Watched {
    /// The stream opened: the bytes of its function's result.
    Opened(Vec<u8>),
    /// One of its items.
    Item(Result<Vec<u8>, Error>),
    /// The device sent this many items that never came.
    Missed(Count<Item, u64>),
    /// It did not open, for this reason.
    Refused(Refusal),
}

/// Opens the stream at `path` with the bytes of its arguments `args`, then gives its items.
pub(crate) fn watch(api: Caller, to: Target, path: &Path, args: Vec<u8>) -> impl Stream<Item = Watched> + Send + use<> {
    let wire = path.wire();
    let opened = async move { device::request(api, to, wire, PathOp::Open(args)).await };
    stream::once_future(opened).flat_map(|answer| match answer {
        Ok(PathAnswer::Stream { opened, items }) => stream::once(Watched::Opened(opened)).chain(items.map(Watched::Item)).boxed(),
        Ok(PathAnswer::Bytes(_) | PathAnswer::Observed(_) | PathAnswer::Api(_)) => {
            refused("the device answered a value, not a stream".to_owned())
        }
        Ok(PathAnswer::Positioned { .. }) => refused("a counted or reliable stream; this view shows plain ones".to_owned()),
        Err(error) => refused(error),
    })
}

/// Observes the property at `path`, then gives its value now and at each change.
pub(crate) fn observe(api: Caller, to: Target, path: &Path) -> impl Stream<Item = Watched> + Send + use<> {
    let mut level = path.wire();
    let index = level.pop();
    let observed = async move {
        let index = index.ok_or_else(|| Refusal::from("the device's root is no property".to_owned()))?;
        let mode = ObserveMode::OnChange { min: Micros::new(0) };
        let asked = vec![ObserveProperty { index, mode }];
        let answer = device::observe(api, to, level, asked).await?;
        match answer.refused.first() {
            Some(refused) => Err(Refusal::from(format!("the device does not let it be observed: {:?}", refused.reason))),
            None => Ok(answer.updates),
        }
    };
    stream::once_future(observed).flat_map(|answer| match answer {
        Ok(updates) => stream::once(Watched::Opened(Vec::new())).chain(updates.filter_map(update)).boxed(),
        Err(why) => refused(why),
    })
}

/// What an update of an observed property shows. A lost link shows nothing: the view ends its streams when the
/// device leaves.
fn update(update: Result<Observed, Error>) -> Option<Watched> {
    match update {
        Ok(Observed::Value { value, .. }) => Some(Watched::Item(Ok(value))),
        Ok(Observed::Missed { updates }) => Some(Watched::Missed(Count::new(updates.into()))),
        Err(error) => Some(Watched::Item(Err(error))),
        // Disconnected, Resumed, Ended, and what a later wire_weaver adds.
        Ok(_) => None,
    }
}

fn refused(why: impl Into<Refusal>) -> stream::Boxed<Watched> {
    stream::once(Watched::Refused(why.into())).boxed()
}

/// Opens each view of `views` on the device of `role`, one after the other.
pub(crate) fn views(api: Caller, role: String, views: Vec<Opening>) -> Pending {
    Box::pin(async move {
        let cx = api.cx();
        for view in views {
            let named = MaxLen::new(role.clone()).map(RoleOwned).map_err(|_too_long| format!("the role {role} is too long"));
            let path = MaxLen::new(view.path.clone()).map_err(|_too_long| format!("the path {} is too long", view.path));
            let kind = MaxLen::new(view.kind.to_owned()).map_err(|_too_long| format!("the kind {} is too long", view.kind));
            let asked = named.and_then(|role| Ok((kind?, SourceRefOwned { role, path: path? })));
            let result = match asked {
                Ok((kind, source)) => api
                    .layouts()
                    .open_widget(&cx, kind, Some(WidgetSourceOwned::Device(source)), None, None, None)
                    .await
                    .map_err(|e| e.to_string()),
                Err(why) => Err(why),
            };
            if let Err(why) = result {
                return Done::Views(Err(format!("{} on {} did not open: {why}", view.kind, view.path)));
            }
        }
        Done::Views(Ok(()))
    })
}

/// Connects the device of `role` through the hub.
pub(crate) fn connect(api: Caller, role: String) -> Pending {
    Box::pin(async move {
        let result = match MaxLen::new(role.clone()) {
            Ok(named) => api.hub().connect(&api.cx(), RoleOwned(named)).await.map_err(|e| e.to_string()),
            Err(_too_long) => Err(format!("the role {role} is too long")),
        };
        Done::Connected(result.map_err(|why| format!("Connecting {role} failed: {why}")))
    })
}
