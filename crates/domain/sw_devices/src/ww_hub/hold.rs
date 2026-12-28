//! Holds on levels of an open device (SCR-10): the device guards its outputs there itself once the signs of life stop.

use crate::lock::locked;
use crate::port::HoldRefused;
use core::fmt;
use core::time::Duration;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::sync::{RwLock, mpsc, oneshot};
use wire_weaver::call::BoxFuture;
use wire_weaver::prelude::UNib32;
pub use wire_weaver_client::ww_client_server::hold::HoldEnd;
use wire_weaver_client::ww_client_server::hold::{
    HeldWriteOwned, HoldDescriptionOwned, HoldEvent, HoldTerms, ValuesKeptOwned, WithoutHost,
};
use wire_weaver_client::ww_client_server::{ErrorKindOwned, PathKind, ResourceIndex};
use wire_weaver_client::{Commander, Error, Hold};

/// The name the device tells other programs that ask for the level.
const WHO: &str = "Scopewright";
/// Most lists and ends that wait for the device.
const ASKED_MAX: usize = 64;

/// A write the device makes itself: the ids of the property from the root of the device's API, and the value's bytes.
pub type HoldWrite = (Vec<u32>, Vec<u8>);

/// A level that was taken.
#[derive(Debug)]
pub struct HeldLevel {
    /// The hold.
    pub hold: LevelHold,
    /// What the device writes when the hold is closed.
    pub at_close: Vec<HoldWrite>,
    /// Why a person may not leave the outputs on without a host.
    pub no_leave: Option<&'static str>,
}

/// A write of a list that the device does not keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotKept {
    // spirit-level: allow(exact-units-plain-number) a place in the caller's list of writes, which a slice takes as a usize
    /// Its place in the list; `None` when the answer had no room for it.
    pub index: Option<usize>,
    /// The device's reason.
    pub why: String,
}

/// What the task of a hold is asked.
enum Asked {
    Values(Vec<HeldWriteOwned>, oneshot::Sender<Result<Vec<NotKept>, String>>),
    End(HoldEnd, oneshot::Sender<Result<(), String>>),
}

/// The hold as its task and its signs of life share it; `None` once it ended.
struct Shared {
    hold: RwLock<Option<Hold>>,
    /// Why it was lost.
    lost: Mutex<Option<String>>,
}

impl Shared {
    fn lose(&self, error: &Error) {
        locked(&self.lost).get_or_insert_with(|| reason(error));
    }
}

/// A hold on a level. Dropped before its end, the device takes the program for lost.
pub struct LevelHold {
    every: Duration,
    /// How many ids lead to the level.
    depth: usize,
    shared: Arc<Shared>,
    asks: mpsc::Sender<Asked>,
    runtime: Handle,
}

impl fmt::Debug for LevelHold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelHold").field("every", &self.every).finish_non_exhaustive()
    }
}

/// `error` without what repeats in front of the reason of a lost hold.
fn reason(error: &Error) -> String {
    let told = error.to_string();
    match error {
        Error::HoldLost(_) => told.split_once(" ago: ").map_or(told.clone(), |(_, why)| why.to_owned()),
        _ => told,
    }
}

fn path(ids: &[u32]) -> Vec<ResourceIndex> {
    ids.iter().map(|id| ResourceIndex::new(UNib32(*id))).collect()
}

fn ids(path: &[ResourceIndex]) -> impl Iterator<Item = u32> {
    path.iter().map(|id| id.get().0)
}

/// Whether `error` says that the device knows no hold there.
fn is_unsupported(error: &Error) -> bool {
    match error {
        Error::RemoteError(e) => matches!(e.kind, ErrorKindOwned::OperationNotSupported | ErrorKindOwned::Unimplemented),
        Error::OlderProtocol { .. } => true,
        _ => false,
    }
}

fn refused(error: &Error) -> HoldRefused {
    if is_unsupported(error) {
        HoldRefused::Unsupported
    } else {
        HoldRefused::Refused(error.to_string())
    }
}

/// Why a person may not leave the outputs of a level with `terms` on without a host.
fn no_leave(terms: &HoldTerms) -> Option<&'static str> {
    if terms.required {
        Some("it takes no writes there without a hold")
    } else if !terms.keep_going {
        Some("its outputs must not go on without a host")
    } else {
        None
    }
}

/// What the device writes when a hold on the level at `level` is closed: the values declared for that, else those for a
/// loss.
fn at_close(level: &[u32], told: &HoldDescriptionOwned) -> Vec<HoldWrite> {
    let of = |event: HoldEvent| {
        let values = told.values.iter().filter(move |value| value.event == event);
        values.map(|value| (level.iter().copied().chain(ids(&value.path)).collect(), value.value.to_vec()))
    };
    let closed: Vec<HoldWrite> = of(HoldEvent::Closed).collect();
    if closed.is_empty() { of(HoldEvent::Lost).collect() } else { closed }
}

/// Takes the level at `level` of the device behind `cmd`. Runs on the port's runtime.
pub(super) async fn take(cmd: Commander, level: Vec<u32>) -> Result<HeldLevel, HoldRefused> {
    let at = path(&level);
    let prepared = || cmd.prepare_hold(PathKind::absolute(&at), WHO);
    let told = prepared().describe().send().await.map_err(|e| refused(&e))?;
    let terms = told.terms.as_ref().ok_or(HoldRefused::Unsupported)?;
    if terms.without_host == WithoutHost::KeepGoing && !terms.required {
        // a person set the device so: it guards nothing here
        return Err(HoldRefused::Unsupported);
    }
    let hold = prepared().take().await.map_err(|e| refused(&e))?;
    let every = hold.feed_every();
    let shared = Arc::new(Shared { hold: RwLock::new(Some(hold)), lost: Mutex::default() });
    let (asks, asked) = mpsc::channel(ASKED_MAX);
    let runtime = Handle::current();
    runtime.spawn(does(shared.clone(), asked));
    Ok(HeldLevel {
        at_close: at_close(&level, &told),
        no_leave: no_leave(terms),
        hold: LevelHold { every, depth: level.len(), shared, asks, runtime },
    })
}

/// Does what is asked of a hold, one after the other, until it ends or nobody has it any more.
async fn does(shared: Arc<Shared>, mut asked: mpsc::Receiver<Asked>) {
    const ENDED: &str = "the hold ended";
    // an answer nobody waits for is dropped
    while let Some(ask) = asked.recv().await {
        match ask {
            Asked::Values(writes, answer) => {
                let told = match &*shared.hold.read().await {
                    Some(hold) => hold.values(writes).send().await.map(not_kept).map_err(|e| reason(&e)),
                    None => Err(ENDED.to_owned()),
                };
                answer.send(told).ok();
            }
            Asked::End(how, answer) => {
                let hold = shared.hold.write().await.take();
                let told = match hold {
                    Some(hold) => hold.end(how).send().await.map(drop).map_err(|e| reason(&e)),
                    None => Err(ENDED.to_owned()),
                };
                answer.send(told).ok();
                return;
            }
        }
    }
}

fn not_kept(kept: ValuesKeptOwned) -> Vec<NotKept> {
    let named = kept.refused.into_iter().map(|refused| NotKept {
        index: usize::try_from(refused.index.get().0).ok(),
        why: Error::RemoteError(refused.error).to_string(),
    });
    let rest = (kept.more.get().0 > 0).then(|| NotKept {
        index: None,
        why: "the device refused more values than its answer names".to_owned(),
    });
    named.chain(rest).collect()
}

impl LevelHold {
    /// How often the device wants a sign of life.
    #[must_use]
    pub fn every(&self) -> Duration {
        self.every
    }

    /// Gives a sign of life, without waiting for the answer: [Self::check] tells of a loss.
    pub fn sign(&self) {
        let shared = self.shared.clone();
        self.runtime.spawn(async move {
            let alive = match &*shared.hold.read().await {
                Some(hold) => hold.alive().await,
                None => Ok(()),
            };
            if let Err(e) = alive {
                shared.lose(&e);
            }
        });
    }

    /// Whether the level is held, as far as this app knows.
    ///
    /// # Errors
    ///
    /// Why it was lost.
    pub fn check(&self) -> Result<(), String> {
        // one that ends now says nothing new
        if let Ok(hold) = self.shared.hold.try_read()
            && let Some(Err(e)) = hold.as_ref().map(Hold::check)
        {
            self.shared.lose(&e);
        }
        locked(&self.shared.lost).clone().map_or(Ok(()), Err)
    }

    /// Replaces the values the device writes, in this order, when it takes the program for lost. The answer names those it
    /// does not keep.
    pub fn values(&self, writes: Vec<HoldWrite>) -> BoxFuture<'static, Result<Vec<NotKept>, String>> {
        let writes = writes
            .into_iter()
            .map(|(ids, value)| HeldWriteOwned { path: path(ids.get(self.depth..).unwrap_or_default()), value });
        let (answer, answered) = oneshot::channel();
        self.asks(Asked::Values(writes.collect(), answer), answered)
    }

    /// Ends the hold: closed when the program is done, lost when the device has to do its part, left to keep the outputs.
    pub fn end(&self, how: HoldEnd) -> BoxFuture<'static, Result<(), String>> {
        let (answer, answered) = oneshot::channel();
        self.asks(Asked::End(how, answer), answered)
    }

    /// Asks at once, whether or not the answer is waited for.
    fn asks<T: Send + 'static>(&self, ask: Asked, answered: oneshot::Receiver<Result<T, String>>) -> BoxFuture<'static, Result<T, String>> {
        let sent = self.asks.try_send(ask).map_err(|e| format!("the hold takes no more: {e}"));
        Box::pin(async move {
            sent?;
            answered.await.unwrap_or_else(|_gone| Err("the hold ended".to_owned()))
        })
    }
}
