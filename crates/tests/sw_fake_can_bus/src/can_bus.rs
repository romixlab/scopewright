//! [FakeCanBus]: a fifth fake device, a CAN adapter with two buses that serve `ww_can_bus::Can`: a test feeds the frames
//! they receive, the frames they lose and the errors they see, and reads what was sent.
//!
//! That trait names no local form, so the fake answers its paths by hand, by the names in its own model.

use crate::{changes, room};
use futures_lite::StreamExt as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::watch;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, decode, encode, no_item, not_done};
use wire_weaver::call::{BoxFuture, Error, ItemSource, ItemStream, item_stream, next_item};
use wire_weaver::observe::{LocalObservation, ObserveProperty, ObserveRefusal};
use wire_weaver::shrink_wrap::UNib32;
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_api::prelude::*;
use ww_can_bus::{BusError, ErrorState, FrameOwned, RxFrameOwned, Status, TxFrameOwned};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelLocationOwned, ApiLevelOwned, PropertyAccess};
use ww_si::units::Item;
use ww_si::{Count, Second};

ww_codegen!(crate::can_bus::FakeCanBusApi, bundle = "no_docs");

/// A CAN adapter.
#[ww_api_root]
pub trait FakeCanBusApi {
    /// Its buses.
    ww_impl!(can[]: ww_can_bus::Can);
}

/// How many buses the adapter has.
pub const CAN_BUSES: usize = 2;
/// The session of every counted stream of a bus: the fake never restarts, so it has one.
const SESSION: u32 = 1;

/// What a counted stream of a bus was fed.
#[derive(Debug, Clone)]
enum Fed {
    /// An item, as its bytes, at a time of the device.
    Item(Second, Vec<u8>),
    /// So many the device lost.
    Lost(Count<Item, u64>),
}

/// One bus of the adapter.
#[derive(Debug)]
pub struct FakeBus {
    received: watch::Sender<Vec<Fed>>,
    errors: watch::Sender<Vec<Fed>>,
    status: watch::Sender<Status>,
    sent: watch::Sender<Vec<TxFrameOwned>>,
    /// Whether its queue is full: a send waits until it is not.
    is_full: watch::Sender<bool>,
    /// How often a host asked it to change how it runs.
    changes: AtomicUsize,
}

impl Default for FakeBus {
    fn default() -> Self {
        let status = Status {
            state: ErrorState::Active,
            tec: 0,
            rec: 0,
            last_error: None,
            last_data_error: None,
        };
        Self {
            received: watch::Sender::default(),
            errors: watch::Sender::default(),
            status: watch::Sender::new(status),
            sent: watch::Sender::default(),
            is_full: watch::Sender::new(false),
            changes: AtomicUsize::new(0),
        }
    }
}

impl FakeBus {
    /// Receives `frame` at the device's time `at`.
    pub fn receive(&self, at: Second, frame: FrameOwned) {
        let bytes = encode(&RxFrameOwned { frame, filter: None }).expect("a frame encodes");
        feed(&self.received, Fed::Item(at, bytes));
    }

    /// Loses `count` frames, as a full receive queue does.
    pub fn lose(&self, count: Count<Item, u64>) {
        feed(&self.received, Fed::Lost(count));
    }

    /// Sees `error` on the bus at the device's time `at`.
    pub fn error(&self, at: Second, error: BusError) {
        feed(&self.errors, Fed::Item(at, encode(&error).expect("an error encodes")));
    }

    /// Its error state and counters are `status` from now on.
    pub fn set_status(&self, status: Status) {
        self.status.send_replace(status);
    }

    /// Whether its transmit queue is full: a frame sent meanwhile waits until it is not.
    pub fn set_full(&self, is_full: bool) {
        self.is_full.send_replace(is_full);
    }

    /// The frames sent on it, oldest first.
    pub fn sent(&self) -> Vec<TxFrameOwned> {
        self.sent.borrow().clone()
    }

    /// How often a host asked it to change its bit rate, its mode or its filters; the fake refuses each.
    pub fn changes_asked(&self) -> usize {
        self.changes.load(Ordering::Relaxed)
    }

    /// Does `op` on the item `name` of the bus, which lies at `path`.
    async fn serve(&self, name: &str, op: PathOp, path: &[u32]) -> Result<PathAnswer, Error> {
        match (name, op) {
            ("rx", PathOp::Open(_)) => Ok(counted(&self.received, 0)),
            ("rx", PathOp::Resume(cursor)) => resumed(&self.received, cursor),
            ("bus_errors", PathOp::Open(_)) => Ok(counted(&self.errors, 0)),
            ("bus_errors", PathOp::Resume(cursor)) => resumed(&self.errors, cursor),
            ("status", PathOp::Read) => encode(&*self.status.borrow()).map(PathAnswer::Bytes),
            ("tx", PathOp::Sink(frames)) => self.send(frames).await.map(|()| PathAnswer::Bytes(Vec::new())),
            ("configure" | "set_mode" | "recover" | "set_filters" | "set_layout" | "set_termination" | "tx_buffer", op) => {
                self.changes.fetch_add(1, Ordering::Relaxed);
                Err(not_done(&op, path))
            }
            (_, op) => Err(not_done(&op, path)),
        }
    }

    async fn send(&self, mut frames: ItemSource<Vec<u8>>) -> Result<(), Error> {
        while let Some(bytes) = next_item(&mut frames).await {
            let frame: TxFrameOwned = decode(&bytes)?;
            let mut is_full = self.is_full.subscribe();
            // the sender lives as long as the bus
            is_full.wait_for(|is_full| !is_full).await.map_err(|gone| Error::unavailable(gone.to_string()))?;
            self.sent.send_modify(|sent| {
                room(sent);
                sent.push(frame);
            });
        }
        Ok(())
    }

    fn observe(&self, properties: Vec<ObserveProperty>, name: impl Fn(u32) -> Option<String>) -> PathAnswer {
        let mut observed = LocalObservation::new();
        for property in properties {
            let index = property.index;
            if !observed.is_first(index) || !observed.takes(property) {
                continue;
            }
            if name(index).as_deref() == Some("status") {
                observed.add(index, changes(&self.status));
            } else {
                observed.refuse(index, ObserveRefusal::NotObservable);
            }
        }
        PathAnswer::Observed(observed.finish())
    }
}

fn feed(stream: &watch::Sender<Vec<Fed>>, fed: Fed) {
    stream.send_modify(|all| {
        room(all);
        all.push(fed);
    });
}

/// A counted stream of what was `fed`, from the entry that has the position `from` on.
fn counted(fed: &watch::Sender<Vec<Fed>>, from: u64) -> PathAnswer {
    let start = futures_lite::stream::once(Ok(Positioned::Session(Session::new(SESSION, from))));
    let state = (fed.subscribe(), 0_usize, 0_u64);
    let items: ItemStream<Positioned<Vec<u8>>> =
        item_stream(futures_lite::stream::unfold(state, move |(mut fed, mut next, mut pos)| async move {
            loop {
                let entry = fed.borrow_and_update().get(next).cloned();
                let Some(entry) = entry else {
                    fed.changed().await.ok()?;
                    continue;
                };
                let at = pos;
                next += 1;
                let (units, item) = match entry {
                    Fed::Item(t, value) => (
                        1,
                        Positioned::Item {
                            pos: at,
                            units: 1,
                            t: Some(t),
                            clock_epoch: None,
                            run: Run::Live,
                            value,
                        },
                    ),
                    Fed::Lost(lost) => (lost.get(), Positioned::Gap { run: Run::Live, at, units: lost.get(), cause: Cause::Device }),
                };
                pos += units;
                if at >= from {
                    return Some((Ok(item), (fed, next, pos)));
                }
            }
        }));
    PathAnswer::Positioned { opened: Vec::new(), items: item_stream(start.chain(items)) }
}

fn resumed(fed: &watch::Sender<Vec<Fed>>, cursor: Cursor) -> Result<PathAnswer, Error> {
    if cursor.session == SESSION {
        Ok(counted(fed, cursor.pos))
    } else {
        Err(Error::unavailable("no such session of the stream"))
    }
}

/// What the fake holds.
#[derive(Debug, Default)]
struct State {
    buses: [FakeBus; CAN_BUSES],
}

/// The state as [CanByPath] serves it.
struct Served(Arc<State>);

/// The buses by path.
struct CanByPath {
    served: Served,
    api: Arc<ApiBundleOwned>,
}

impl CanByPath {
    fn new(served: Served) -> Self {
        Self { served, api: api() }
    }

    fn with_api(self, api: Arc<ApiBundleOwned>) -> Self {
        Self { api, ..self }
    }

    /// The name of the item `id` of a bus; `None` for one that its model leaves out.
    fn name(&self, id: u32) -> Option<String> {
        let level = self.api.root.items.iter().find(|item| item.ident == "can")?;
        if let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &level.kind
            && omitted.contains(&UNib32(id))
        {
            return None;
        }
        let item = level.get_as_level(&self.api).ok()?.items.iter().find(|item| item.id.0 == id)?;
        Some(item.ident.clone())
    }

    async fn answer(&self, path: &[u32], op: PathOp) -> Result<PathAnswer, Error> {
        let array = self.api.root.items.iter().find(|item| item.ident == "can").map(|item| item.id.0);
        let (Some(first), rest) = (path.first().copied(), path.get(1..).unwrap_or_default()) else {
            return Err(no_item(path));
        };
        if Some(first) != array {
            return Err(no_item(path));
        }
        let bus = |at: u32| usize::try_from(at).ok().and_then(|at| self.served.0.buses.get(at)).ok_or_else(|| no_item(path));
        match (rest, op) {
            ([], PathOp::Read) => {
                let all = (0..).take(CAN_BUSES).map(UNib32).collect();
                encode(&ValidIndicesOwned::List(all)).map(PathAnswer::Bytes)
            }
            ([at], PathOp::Observe(properties)) => Ok(bus(*at)?.observe(properties, |id| self.name(id))),
            ([at, item], op) => {
                let name = self.name(*item).ok_or_else(|| no_item(path))?;
                bus(*at)?.serve(&name, op, path).await
            }
            _ => Err(no_item(path)),
        }
    }
}

impl ByPath for CanByPath {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(self.api.clone())
    }

    fn request<'a>(&'a self, _cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(self.answer(path, op))
    }
}

/// A fake CAN adapter in memory that serves [FakeCanBusApi] with its model, as a mount backend.
pub struct FakeCanBus {
    by_path: CanByPath,
    state: Arc<State>,
}

crate::fake_device!(FakeCanBus, CanByPath, Served, api);

impl FakeCanBus {
    /// An adapter that tells a host each change of its buses' `status` when `is_observed`, else answers reads of it alone.
    ///
    /// # Panics
    ///
    /// When `ww_can_bus::Can` has no property `status` any more.
    pub fn with_status(is_observed: bool) -> Self {
        Self::with_model(|model| {
            let status = can_level(model).items.iter_mut().find(|item| item.ident == "status");
            let ApiItemKindOwned::Property { access, .. } = &mut status.expect("a bus has a status").kind else {
                unreachable!("the status of a bus is a property");
            };
            *access = PropertyAccess::ReadOnly { observe: is_observed };
        })
    }

    /// An adapter that leaves the optional `bus_errors` out.
    ///
    /// # Panics
    ///
    /// When `ww_can_bus::Can` has no stream `bus_errors` any more.
    pub fn without_bus_errors() -> Self {
        Self::with_model(|model| {
            let errors = can_level(model).items.iter().find(|item| item.ident == "bus_errors");
            let errors = errors.expect("a bus can have a stream of errors").id;
            let buses = model.root.items.iter_mut().find(|item| item.ident == "can");
            let ApiItemKindOwned::Trait { omitted, .. } = &mut buses.expect("the adapter has buses").kind else {
                unreachable!("the buses serve a trait");
            };
            omitted.get_or_insert_default().push(errors);
        })
    }

    /// Its buses, `can[0]` first.
    pub fn buses(&self) -> &[FakeBus; CAN_BUSES] {
        &self.state.buses
    }
}

/// The trait of a bus in `model`.
fn can_level(model: &mut ApiBundleOwned) -> &mut ApiLevelOwned {
    let level = model.traits.iter_mut().find_map(|level| match level {
        ApiLevelLocationOwned::InLine { level, .. } if level.trait_name == "Can" => Some(level),
        _ => None,
    });
    level.expect("the model holds the trait of its buses")
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    crate::cached_api(&API, &FAKE_CAN_BUS_API_BUNDLE)
}
