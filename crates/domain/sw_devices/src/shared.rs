//! A device whose streams are opened once for all who read them (DEV-37).
//!
//! A device's client gives a stream to one reader: a second open ends the first one's. [SharedStreams] stands in the
//! device's slot, so whatever opens a stream there, a tile, a level, a recording or an agent, shares it with those who
//! have it open. One who comes later starts at the next item, told as the start of its session; one who resumes gets
//! what is still kept from its cursor on. The last one who leaves closes the stream.
//!
//! No task runs for it: each reader that is polled takes what the device sent for all of them. A stream opened with
//! other arguments goes to the device as a new one, as do requests that open no stream.

mod kept;
mod reader;

pub use self::kept::{SHARED_BYTES_MAX, SHARED_ITEMS_MAX};

use self::kept::{Kept, Piece, Place};
use self::reader::Reader;
use crate::lock::locked;
use crate::wakers::Wakers;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll, Waker};
use std::sync::{Arc, Mutex, Weak};
use sw_tree::slots::Loaded;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, item_at};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::stream::{Cursor, Positioned};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// A device whose streams all readers share; every other request goes to it as it is.
pub struct SharedStreams {
    device: Arc<dyn MountBackend>,
    /// The streams that are open, one per path and arguments.
    open: Mutex<Vec<Weak<Shared>>>,
}

impl core::fmt::Debug for SharedStreams {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SharedStreams").field("open", &locked(&self.open).len()).finish_non_exhaustive()
    }
}

impl SharedStreams {
    /// `device`, its streams shared.
    pub fn new(device: Arc<dyn MountBackend>) -> Self {
        Self { device, open: Mutex::default() }
    }

    /// Whether the item at `path` is a stream the device sends.
    fn is_stream(&self, path: &[u32]) -> bool {
        let api = self.device.api();
        let item = api.as_deref().and_then(|api| item_at(api, path));
        item.is_some_and(|item| item.kind.as_stream_fn().is_some())
    }

    /// A reader of the stream at `path` as `asked`: of the one that is open, else of a new one.
    fn reader(&self, cx: &CallContext, path: &[u32], asked: Asked) -> Reader {
        let from = asked.from();
        let mut open = locked(&self.open);
        open.retain(|shared| shared.strong_count() > 0);
        let running: Vec<Arc<Shared>> = open.iter().filter_map(Weak::upgrade).collect();
        let loaded = Loaded::of(&self.device.presence());
        // one of the module that was in a slot before ends, and nobody joins it any more
        let found = running.iter().find(|shared| shared.loaded == loaded && shared.serves(path, &asked)).cloned();
        let (shared, from) = found.map_or_else(
            || {
                let shared = Arc::new(Shared::opening((&self.device, loaded), cx, path, asked));
                open.push(Arc::downgrade(&shared));
                (shared, None)
            },
            |shared| (shared, from),
        );
        drop(open);
        // the last hold on a stream closes it, which runs the device's code: not under the lock
        drop(running);
        Reader::join(shared, from)
    }
}

impl ByPath for SharedStreams {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.device.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let asked = match op {
            PathOp::Open(arguments) if self.is_stream(path) => Asked::Open(arguments),
            PathOp::Resume(from) if self.is_stream(path) => Asked::Resume(from),
            op => return self.device.request(cx, path, op),
        };
        Box::pin(self.reader(cx, path, asked).answer())
    }
}

impl MountBackend for SharedStreams {
    fn presence(&self) -> MountPresenceOwned {
        self.device.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.device.presence_changes()
    }
}

/// How a stream is asked for.
enum Asked {
    /// From now on, with these arguments.
    Open(Vec<u8>),
    /// From a cursor on, with the arguments its session was opened with.
    Resume(Cursor),
}

impl Asked {
    fn from(&self) -> Option<Cursor> {
        match self {
            Self::Open(_) => None,
            Self::Resume(from) => Some(*from),
        }
    }
}

/// One open stream of the device.
struct Shared {
    path: Vec<u32>,
    /// The module in the slot when it was opened; the same for as long as the backend is a device's own.
    loaded: Option<Loaded>,
    /// What it was opened with; `None` for a resumed one, whose arguments only the device knows.
    arguments: Option<Vec<u8>>,
    state: Mutex<State>,
    /// Nothing more comes: the next who asks opens it anew.
    over: AtomicBool,
    wakers: Arc<Wakers>,
}

struct State {
    source: Source,
    /// What the open came to; `None` until the device answered.
    opened: Option<Opened>,
    kept: Kept,
    place: Place,
    /// How many readers it had so far: the number of the next one.
    readers: u64,
}

/// Where the items come from.
enum Source {
    Opening(BoxFuture<'static, Result<PathAnswer, Error>>),
    Plain(ItemStream<Vec<u8>>),
    Positioned(ItemStream<Positioned<Vec<u8>>>),
    /// Nothing more comes.
    Over,
}

/// The device's answer to the open, as each reader gets it.
#[derive(Clone)]
enum Opened {
    /// A plain stream, with its function's result.
    Plain(Vec<u8>),
    /// A counted or reliable stream, with its function's result.
    Positioned(Vec<u8>),
    /// The function refused to open it, with this result.
    Refused(Vec<u8>),
    Failed(Arc<Error>),
}

impl Shared {
    /// The stream at `path` of `device`, on its way as `asked`.
    fn opening((device, loaded): (&Arc<dyn MountBackend>, Option<Loaded>), cx: &CallContext, path: &[u32], asked: Asked) -> Self {
        let (arguments, op) = match asked {
            Asked::Open(arguments) => (Some(arguments.clone()), PathOp::Open(arguments)),
            Asked::Resume(from) => (None, PathOp::Resume(from)),
        };
        let (device, cx, at) = (Arc::clone(device), *cx, path.to_vec());
        let opening = Box::pin(async move { device.request(&cx, &at, op).await });
        Self {
            path: path.to_vec(),
            loaded,
            arguments,
            state: Mutex::new(State {
                source: Source::Opening(opening),
                opened: None,
                kept: Kept::default(),
                place: Place::default(),
                readers: 0,
            }),
            over: AtomicBool::new(false),
            wakers: Arc::default(),
        }
    }

    /// Whether it still runs and is the stream at `path` as `asked`.
    fn serves(&self, path: &[u32], asked: &Asked) -> bool {
        let is_same = match (&self.arguments, asked) {
            (Some(opened), Asked::Open(arguments)) => opened == arguments,
            (None, Asked::Open(arguments)) => arguments.is_empty(),
            (_, Asked::Resume(_)) => true,
        };
        is_same && self.path == path && !self.over.load(Ordering::Acquire)
    }

    /// Takes one step of the device's stream for every reader, and wakes those but `reader`, who polls; pending once
    /// nothing is there.
    fn step(&self, reader: u64) -> Poll<()> {
        let waker = Waker::from(Arc::clone(&self.wakers));
        let (step, is_over) = {
            let mut state = locked(&self.state);
            (state.step(&mut Context::from_waker(&waker)), state.is_over())
        };
        if is_over {
            self.over.store(true, Ordering::Release);
        }
        if step.is_ready() {
            self.wakers.wake_but(Some(reader));
        }
        step
    }
}

impl State {
    fn is_over(&self) -> bool {
        matches!(self.source, Source::Over)
    }

    fn is_positioned(&self) -> bool {
        matches!(self.opened, Some(Opened::Positioned(_)))
    }

    fn step(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let next = match &mut self.source {
            Source::Opening(opening) => return opening.as_mut().poll(cx).map(|answer| self.answered(answer)),
            Source::Plain(items) => items.as_mut().poll_next(cx).map(|item| item.map(|item| item.map(Piece::Plain))),
            Source::Positioned(items) => items.as_mut().poll_next(cx).map(|item| item.map(|item| item.map(Piece::Positioned))),
            Source::Over => return Poll::Ready(()),
        };
        next.map(|next| match next {
            Some(item) => {
                let piece = item.unwrap_or_else(|error| Piece::Broken(Arc::new(error)));
                self.place.pass(&piece);
                self.kept.push(piece);
            }
            None => self.source = Source::Over,
        })
    }

    /// Takes the device's `answer` to the open.
    fn answered(&mut self, answer: Result<PathAnswer, Error>) {
        let (source, opened) = match answer {
            Ok(PathAnswer::Stream { opened, items }) => (Source::Plain(items), Opened::Plain(opened)),
            Ok(PathAnswer::Positioned { opened, items }) => (Source::Positioned(items), Opened::Positioned(opened)),
            Ok(PathAnswer::Bytes(refused)) => (Source::Over, Opened::Refused(refused)),
            Ok(PathAnswer::Observed(_)) => {
                let error = Error::internal("the device answered the open of a stream with an observation");
                (Source::Over, Opened::Failed(Arc::new(error)))
            }
            Err(error) => (Source::Over, Opened::Failed(Arc::new(error))),
        };
        self.source = source;
        self.opened = Some(opened);
    }
}

/// An error of the device that several readers get.
#[derive(Debug)]
struct SharedError(Arc<Error>);

impl core::fmt::Display for SharedError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&self.0, f)
    }
}

impl core::error::Error for SharedError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        core::error::Error::source(&*self.0)
    }
}

/// `error` for one more reader: of the same kind, with the same text and the common error it carries.
fn copy_of(error: &Arc<Error>) -> Error {
    match error.common_call() {
        Some(common) => Error::common(common.clone()),
        None => Error::new(error.kind(), SharedError(Arc::clone(error))),
    }
}
