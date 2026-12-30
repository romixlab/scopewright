//! The streams of the modules loaded in the slots of a device, as sources of the device itself (DEV-40): the path of one is
//! the slot's name, then its path in the module, `hub.beats`.
//!
//! A source is of the module it was found in: nothing asked for one module goes to the next in its slot.

use super::missing::{told, unread};
use super::{Filled, Streaming, api_hash};
use crate::host::RecordHost;
use crate::marks;
use std::sync::Arc;
use sw_api_types::{SOURCE_PATH_MAX, SourceRefOwned};
use sw_devices::{DeviceStream, DeviceStreams, Feed, StreamsError, device_streams};
use sw_session_api::{MissingCause, MissingSourcesOwned};
use sw_tree::slots::Loaded;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;
use ww_si::Count;
use ww_si::units::Item;

/// Most streams listed of the modules of one device, so that they leave room for those of others; its observable properties
/// give way to every stream ([super::keep_within]).
const MODULE_STREAMS_MAX: usize = 64;

/// The module a source is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Module {
    /// The slot's name below its device: `hub`, `ext.cast`.
    slot: String,
    loaded: Loaded,
}

impl Module {
    /// Its crate and version, as its tracks name it.
    pub(crate) fn name(&self) -> String {
        self.loaded.to_string()
    }

    /// The slot as an entry of the devices: `box0.hub`.
    pub(crate) fn entry(&self, role: &str) -> String {
        format!("{role}.{}", self.slot)
    }
}

/// What tells the module `presence` says is loaded from any other; `None` for an empty slot.
pub(crate) fn module_mark(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    Loaded::of(&presence).map(|loaded| loaded.mark().into_bytes())
}

/// The slot that `source` is in, whatever is loaded there; `None` for a source of the device's own API.
pub(crate) fn slot_of_source<H: RecordHost>(process: &H, source: &SourceRefOwned) -> Option<Arc<MountCell>> {
    let within = |slot: &str| source.path.as_str().strip_prefix(slot).is_some_and(|rest| rest.starts_with('.'));
    let mut slots = process.devices().slots_of(source.role.0.as_str()).into_iter();
    slots.find_map(|(slot, cell)| within(&slot).then_some(cell))
}

/// A loaded module as it was read.
struct Read {
    module: Module,
    cell: Arc<MountCell>,
    /// The hash of its API.
    hash: Vec<u8>,
    found: Result<DeviceStreams, StreamsError>,
    /// How many of its streams are not in `found`: past [MODULE_STREAMS_MAX], or with too long a path.
    left_out: Count<Item, u64>,
}

/// The modules loaded in the slots of the device under `role`, each stream named by its slot too. One that changes while it is
/// read is left out: its change has the sources read again.
async fn read<H: RecordHost>(process: &H, cx: &CallContext, role: &str) -> Vec<Read> {
    let mut all = Vec::new();
    let mut room = MODULE_STREAMS_MAX;
    for (slot, cell) in process.devices().slots_of(role) {
        let (Some(loaded), Some(hash)) = (Loaded::of(&cell.presence()), api_hash(&cell)) else {
            continue;
        };
        let mut found = device_streams(&*cell, cx).await;
        if Loaded::of(&cell.presence()).as_ref() != Some(&loaded) {
            continue;
        }
        let left_out = found.as_mut().map_or(Count::new(0), |found| fit(&slot, &mut found.streams, &mut room));
        all.push(Read { module: Module { slot, loaded }, cell, hash, found, left_out });
    }
    all
}

/// Names `streams` as those of a module in `slot` and leaves out what does not fit: a path past [SOURCE_PATH_MAX], a stream
/// past `room`. Gives how many.
fn fit(slot: &str, streams: &mut Vec<DeviceStream>, room: &mut usize) -> Count<Item, u64> {
    let listed = streams.len();
    streams.retain_mut(|stream| {
        stream.name = format!("{slot}.{}", stream.name);
        let is_stream = matches!(stream.feed, Feed::Stream);
        let kept = stream.name.len() <= SOURCE_PATH_MAX && (!is_stream || *room > 0);
        *room -= usize::from(kept && is_stream);
        kept
    });
    Count::new((listed - streams.len()) as u64)
}

/// The modules of the device under `role` with their streams. One that does not tell them is logged.
pub(super) async fn streaming<H: RecordHost>(process: &H, cx: &CallContext, role: &str) -> Vec<Streaming> {
    let mut all = Vec::new();
    for Read { module, cell, hash, found, left_out } in read(process, cx, role).await {
        let entry = module.entry(role);
        let DeviceStreams { api, streams, left_out: properties, gaps, clock } = match found {
            Ok(found) => found,
            Err(error) => {
                marks::no_streams(&entry, &error);
                continue;
            }
        };
        for gap in &gaps {
            marks::no_streams(&entry, &gap.why);
        }
        let left_out = left_out.get().saturating_add(properties.get());
        if left_out > 0 {
            marks::properties_left_out(&entry, Count::new(left_out));
        }
        let served = module.loaded.mark().into_bytes();
        let own = OneModule { cell: Arc::clone(&cell), mark: served.clone() };
        all.push(Streaming {
            role: role.to_owned(),
            device: Arc::new(Filled::new(own, &streams)),
            mount: cell,
            served,
            module: Some(module),
            api,
            hash,
            streams,
            clock,
            sound: None,
        });
    }
    all
}

/// What [streaming] leaves out of the modules of the device under `role`, each with why.
pub(super) async fn missing<H: RecordHost>(process: &H, cx: &CallContext, role: &str) -> Vec<MissingSourcesOwned> {
    let mut all = Vec::new();
    for Read { module, found, left_out, .. } in read(process, cx, role).await {
        let slot = module.slot.as_str();
        match found {
            Err(error) => all.push(unread(role, Some(slot), &error)),
            Ok(found) => all.extend(found.gaps.iter().map(|gap| unread(role, Some(&format!("{slot}.{}", gap.name)), &gap.why))),
        }
        if left_out.get() > 0 {
            let why = format!(
                "{} of its streams and properties are left out: the modules of a device have at most {MODULE_STREAMS_MAX} streams, \
                 each with a path of at most {SOURCE_PATH_MAX} bytes",
                left_out.get()
            );
            all.push(told(role, Some(slot), MissingCause::Unread, &why));
        }
    }
    all
}

/// One module in a slot. Once another is there, or none, it answers no more.
struct OneModule {
    cell: Arc<MountCell>,
    /// What [module_mark] tells of it.
    mark: Vec<u8>,
}

impl ByPath for OneModule {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.cell.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if module_mark(self.cell.presence()).as_ref() != Some(&self.mark) {
            let error = Error::unavailable("the module is not in its slot any more");
            return Box::pin(core::future::ready(Err(error)));
        }
        self.cell.request(cx, path, op)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::samples;

    #[test]
    fn a_module_lists_what_fits_under_its_slot() {
        let named = |name: &str| DeviceStream { name: name.to_owned(), ..samples() };
        let property = DeviceStream { feed: Feed::Property { batched: false }, ..named("load") };
        let mut streams = vec![named("beats"), named(&"x".repeat(SOURCE_PATH_MAX)), named("late"), property];
        let mut room = 1;
        assert_eq!(fit("hub", &mut streams, &mut room).get(), 2, "too long, and past the room");
        let names: Vec<_> = streams.iter().map(|stream| stream.name.as_str()).collect();
        assert_eq!((names.as_slice(), room), (["hub.beats", "hub.load"].as_slice(), 0));
    }
}
