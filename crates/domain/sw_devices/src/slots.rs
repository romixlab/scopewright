//! The mount slots of an open device as the session mounts them (DEV-40): [slots_of] finds them, and a [SlotModule] sees to
//! it that what is asked of one module never goes to the next one in its slot.

use core::fmt;
use core::pin::Pin;
use futures_lite::future::{or, poll_once};
use futures_lite::{StreamExt as _, stream};
use std::sync::Arc;
use sw_tree::slots::{DeviceSlots, Loaded, device_slots};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::observe::{Observation, Observed};
use wire_weaver::slot::{BuiltFor, MountBackend};
use wire_weaver::ww_api::mount::{ApiTag, MountPresenceOwned};
use ww_self::ApiBundleOwned;

/// The slots of `device`, none for one that tells no API.
pub async fn slots_of(device: &dyn MountBackend, cx: &CallContext) -> DeviceSlots {
    let Some(api) = device.api() else { return DeviceSlots::default() };
    let read = |path: Vec<u32>| async move {
        let answer = device.request(cx, &path, PathOp::Read).await;
        answer.and_then(PathAnswer::into_bytes).map_err(|error| error.to_string())
    };
    device_slots(&api, read).await
}

/// Asks `backend` for `op` at `path` in the API the request was `built_for`; `None` is a request of this process that names
/// none, which is not compared.
pub fn request_built_for<'a>(
    backend: &'a dyn MountBackend,
    cx: &'a CallContext,
    built_for: Option<BuiltFor>,
    path: &'a [u32],
    op: PathOp,
) -> BoxFuture<'a, Result<PathAnswer, Error>> {
    match built_for {
        Some(built_for) => backend.request_for(cx, built_for, path, op),
        None => backend.request(cx, path, op),
    }
}

/// Resolves with the reason once a module is no longer the one in its slot.
type Gone = Pin<Box<dyn Future<Output = Error> + Send>>;

/// A slot of a device as the session mounts it. A request is for the module in the slot when it is made: once that one
/// goes or another takes its place, the request, or the stream it opened, ends with an error that says so.
pub struct SlotModule {
    slot: Arc<dyn MountBackend>,
}

impl SlotModule {
    /// The slot `slot`, whose requests go to the API loaded in it.
    pub fn new(slot: Arc<dyn MountBackend>) -> Self {
        Self { slot }
    }

    /// Does `op` at `path` for the API it was `built_for`, while the module of now is in the slot.
    fn ask<'a>(
        &'a self,
        cx: &'a CallContext,
        built_for: Option<BuiltFor>,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(async move {
            let Some(loaded) = Loaded::of(&self.slot.presence()) else {
                return Err(Error::unavailable("nothing is loaded in this slot of the device"));
            };
            let mut gone: Gone = Box::pin(left(self.slot.presence_changes(), loaded));
            // the answer first: one that came is given, also when the module goes right after
            let answer = or(request_built_for(&*self.slot, cx, built_for, path, op), async { Err((&mut gone).await) }).await?;
            Ok(match answer {
                PathAnswer::Stream { opened, items } => PathAnswer::Stream { opened, items: until(items, gone, |_| false) },
                PathAnswer::Positioned { opened, items } => PathAnswer::Positioned { opened, items: until(items, gone, |_| false) },
                PathAnswer::Observed(Observation { granted, refused, updates }) => {
                    let updates = until(updates, gone, |update| matches!(update, Observed::Ended(_)));
                    PathAnswer::Observed(Observation { granted, refused, updates })
                }
                at_once @ (PathAnswer::Bytes(_) | PathAnswer::Api(_)) => at_once,
            })
        })
    }
}

impl fmt::Debug for SlotModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotModule")
            .field("loaded", &Loaded::of(&self.slot.presence()))
            .finish_non_exhaustive()
    }
}

impl ByPath for SlotModule {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.slot.api()
    }

    // spirit-level: allow(near-duplicate-fns) the entry point of a trait: one call into its own `ask`
    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.ask(cx, None, path, op)
    }
}

impl MountBackend for SlotModule {
    fn presence(&self) -> MountPresenceOwned {
        self.slot.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.slot.presence_changes()
    }

    fn api_tag(&self) -> Option<ApiTag> {
        self.slot.api_tag()
    }

    // spirit-level: allow(near-duplicate-fns) the entry point of a trait: one call into its own `ask`
    fn request_for<'a>(
        &'a self,
        cx: &'a CallContext,
        built_for: BuiltFor,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.ask(cx, Some(built_for), path, op)
    }
}

/// Waits until `loaded` is not what `changes` tells any more; why a request to it ends.
async fn left(mut changes: ItemStream<MountPresenceOwned>, loaded: Loaded) -> Error {
    while let Some(change) = changes.next().await {
        match change.map(|presence| Loaded::of(&presence)) {
            Ok(Some(now)) if now == loaded => {}
            Ok(Some(now)) => return Error::unavailable(format!("{loaded} was replaced by {now} in its slot")),
            Ok(None) => return Error::unavailable(format!("{loaded} was taken out of its slot")),
            Err(error) => return Error::unavailable(format!("the slot of {loaded} is not followed any more: {error}")),
        }
    }
    Error::unavailable(format!("the device closed with {loaded} in its slot"))
}

/// `items` until their end, or until `gone` tells why no more come: that is then the last item, also in place of an error or
/// an item that `ends` them, by which the slot itself tells that its module went.
fn until<T: Send + 'static>(items: ItemStream<T>, gone: Gone, ends: fn(&T) -> bool) -> ItemStream<T> {
    let next = move |open: Option<(ItemStream<T>, Gone)>| async move {
        let (mut items, mut gone) = open?;
        let item = or(async { Ok(items.next().await) }, async { Err((&mut gone).await) }).await;
        match item {
            Ok(Some(item)) if item.as_ref().map_or(true, ends) => match poll_once(&mut gone).await {
                Some(why) => Some((Err(why), None)),
                None => Some((item, Some((items, gone)))),
            },
            Ok(Some(item)) => Some((item, Some((items, gone)))),
            Ok(None) => None,
            Err(why) => Some((Err(why), None)),
        }
    };
    Box::pin(stream::unfold(Some((items, gone)), next))
}
