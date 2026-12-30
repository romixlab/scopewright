//! Levels of an open device that a program arms (SCR-10): the device writes the safe values its API declares once the
//! pings stop. Which values these are is worked out from the API, before anything is armed.

use crate::lock::locked;
use crate::port::ArmRefused;
use core::fmt;
use core::time::Duration;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::sync::{RwLock, mpsc, oneshot};
use tokio::time::{Instant, sleep};
use wire_weaver::by_path::ByPath as _;
use wire_weaver::call::BoxFuture;
pub use wire_weaver_client::ww_arming::End as ArmEnd;
use wire_weaver_client::ww_client_server::ErrorKindOwned;
use wire_weaver_client::ww_error::RawCommonErrorOwned;
use wire_weaver_client::{Armed, ArmingLoss, Commander, DeclaredSafe, DynResource, Error, declared_safe};
use ww_self::{ApiItemKindOwned, HoldDecl, SafeEvent};

/// The name the device tells other programs that ask for the level.
const WHO: &str = "Scopewright";
/// Most ends that wait for the device.
const ASKED_MAX: usize = 4;
/// Why a level without the calls that arm it is not armed.
const ARMS_NONE: &str = "its firmware lets no program arm them";
/// What a device says has a level that is still on its way to the safe values of the arming before.
const SAFE_STATE: &str = "the way to its safe state";
/// How long a level is waited for that is on this way, or that the device still takes for armed by this app after a loss.
const FREES_MAX: Duration = Duration::from_secs(5);
/// How long between two looks whether it is free.
const FREES_EVERY: Duration = Duration::from_millis(20);
/// Most levels inside each other whose values are looked at, for an API whose traits hold each other.
const DEPTH_MAX: usize = 16;

/// A level that was armed.
#[derive(Debug)]
pub struct ArmedLevel {
    /// The arming.
    pub arming: LevelArming,
    /// Why nobody may count on the device to set the outputs, although the level is armed; `None` when it does.
    pub not_guarded: Option<String>,
    /// Why a person may not leave the outputs on without a host.
    pub no_leave: Option<&'static str>,
}

/// The end of an arming that nobody here asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArmLost {
    /// Why it ended.
    pub why: String,
    /// The device wrote its safe values, or does so by itself, as far as is known. False when it kept the outputs, when it
    /// could not write a value, and when nobody knows.
    pub is_safe: bool,
}

/// What a device writes to a property by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnValue {
    /// Nothing.
    Nothing,
    /// This value, as it goes over the wire.
    Value(Vec<u8>),
    /// A value that only the device knows, and why.
    NotKnown(String),
}

/// What the API of a device declares for a property below a level that a program arms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnValues {
    /// The level whose end sets it, ids from the root of the device's API.
    pub level: Vec<u32>,
    /// What the device writes when the program is lost.
    pub at_loss: OwnValue,
    /// What it writes when the program is done.
    pub at_close: OwnValue,
}

/// An end, and who waits for its answer.
struct Asked {
    how: ArmEnd,
    answer: oneshot::Sender<Result<(), String>>,
}

/// The arming as its task and its pings share it; `None` once it ended.
struct Shared {
    armed: RwLock<Option<Armed>>,
    /// Why it was lost.
    lost: Mutex<Option<ArmLost>>,
}

impl Shared {
    /// Notes that `armed` was lost to `error`.
    fn lose(&self, armed: &Armed, error: &Error) {
        locked(&self.lost).get_or_insert_with(|| lost(error, armed.keeps_going()));
    }
}

/// An armed level. Dropped before its end, the device takes the program for lost.
pub struct LevelArming {
    every: Duration,
    shared: Arc<Shared>,
    asks: mpsc::Sender<Asked>,
    runtime: Handle,
}

impl fmt::Debug for LevelArming {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelArming").field("every", &self.every).finish_non_exhaustive()
    }
}

/// `error` without what repeats in front of the reason of a lost arming.
fn reason(error: &Error) -> String {
    let told = error.to_string();
    match error {
        Error::ArmingLost(_) => told.split_once(" ago: ").map_or(told.clone(), |(_, why)| why.to_owned()),
        _ => told,
    }
}

/// Whether the device set its safe values, as far as is known, on a level that keeps its outputs without a program or not.
fn is_set(why: &ArmingLoss, keeps_going: bool) -> bool {
    match why {
        ArmingLoss::Ended(end) => !end.kept && end.failed.get().0 == 0,
        // the device counts by itself, so its time is over too: what it does then a person may have chosen
        ArmingLoss::Silent { .. } => !keeps_going,
        _ => false,
    }
}

fn lost(error: &Error, keeps_going: bool) -> ArmLost {
    let is_safe = matches!(error, Error::ArmingLost(lost) if is_set(lost.why(), keeps_going));
    ArmLost { why: reason(error), is_safe }
}

/// Why a person may not leave the outputs of a level with these terms on without a host.
fn no_leave(terms: Option<HoldDecl>) -> Option<&'static str> {
    match terms {
        Some(terms) if terms.required => Some("it takes no writes there without a program"),
        Some(terms) if terms.keep_going => None,
        _ => Some("its outputs must not go on without a host"),
    }
}

/// The terms the API's author gives `level`.
fn terms(level: &DynResource) -> Option<HoldDecl> {
    level.item()?.lifecycle(level.bundle())?.hold
}

/// The level at `ids` of the device behind `cmd`, which a program can arm.
fn armable(cmd: &Commander, ids: &[u32]) -> Result<DynResource, ArmRefused> {
    let api = cmd.api().ok_or_else(|| ArmRefused::Unguarded("it does not describe its API".to_owned()))?;
    let level = DynResource::root(api).descend(ids).map_err(|e| ArmRefused::Unguarded(e.to_string()))?;
    if level.can_arm() {
        Ok(level)
    } else {
        Err(ArmRefused::Unguarded(ARMS_NONE.to_owned()))
    }
}

/// Why it is not known what the device writes at `level` when the program is lost or done; `None` when all is known.
fn not_known(level: &DynResource, depth: usize) -> Option<String> {
    let declared = match declared_safe(level) {
        Ok(declared) => declared,
        Err(e) => return Some(e.to_string()),
    };
    let own = declared.iter().filter(|declared| matches!(declared.event, SafeEvent::Lost | SafeEvent::Closed));
    let mut own = own.filter_map(|declared| {
        let why = declared.value.as_ref().err()?;
        Some(format!("what it sets `{}` to is not known here: {}", declared.property.path(), why.why()))
    });
    own.next().or_else(|| {
        // a level inside belongs to this one, unless it says itself what happens to it
        let inside = level.children().iter().filter(|item| {
            let is_level = matches!(item.kind, ApiItemKindOwned::Trait { .. });
            is_level && item.lifecycle(level.bundle()).is_none()
        });
        let mut inside = inside.filter_map(|item| {
            // one whose definition the device left out says nothing, and no program reaches it
            let inner = level.child(&item.ident).ok().filter(|inner| !inner.is_omitted())?;
            // the elements of an array declare the same
            if item.is_array() { inner.index(0).ok() } else { Some(inner) }
        });
        let depth = depth.checked_sub(1)?;
        inside.find_map(|inner| not_known(&inner, depth))
    })
}

/// Whether `error` says that the device arms nothing there: its API has the calls, its firmware does not serve them.
fn is_unsupported(error: &Error) -> bool {
    if let Error::RemoteError(e) = error
        && matches!(e.kind, ErrorKindOwned::OperationNotSupported | ErrorKindOwned::Unimplemented)
    {
        return true;
    }
    // a server without a table of armed levels; one that has it refuses an arming in no other way than as in use
    matches!(error, Error::OlderProtocol { .. }) || matches!(error.common(), Some(RawCommonErrorOwned::Refused { .. }))
}

fn refused(error: &Error) -> ArmRefused {
    if is_unsupported(error) {
        ArmRefused::Unguarded(ARMS_NONE.to_owned())
    } else {
        ArmRefused::Refused(error.to_string())
    }
}

/// Whether `error` says that the level is about to be free: the arming before is this app's, or it ends.
fn is_ending(error: &Error) -> bool {
    let is_in_use = matches!(error.common(), Some(RawCommonErrorOwned::InUse { .. }));
    let told = error.to_string();
    is_in_use && (told.contains(SAFE_STATE) || told.contains(WHO))
}

/// Arms `level`, once an arming before it has ended.
async fn arm(cmd: &Commander, level: &DynResource) -> Result<Armed, ArmRefused> {
    let since = Instant::now();
    loop {
        let armed = level.prepare_arm(cmd, WHO).map_err(|e| refused(&e))?.send().await;
        match armed {
            Err(e) if is_ending(&e) && since.elapsed() < FREES_MAX => sleep(FREES_EVERY).await,
            armed => return armed.map_err(|e| refused(&e)),
        }
    }
}

/// Arms the level at `level` of the device behind `cmd`. Runs on the port's runtime.
pub(super) async fn take(cmd: Commander, level: Vec<u32>) -> Result<ArmedLevel, ArmRefused> {
    let level = armable(&cmd, &level)?;
    let terms = terms(&level);
    let not_known = not_known(&level, DEPTH_MAX);
    let armed = arm(&cmd, &level).await?;
    let keeps_going = armed.keeps_going().then(|| "a person set it to keep them without a program".to_owned());
    if let Some(why) = &keeps_going
        && terms.is_none_or(|terms| !terms.required)
    {
        // it guards nothing here, and gives the level back as it was; unanswered, it keeps the outputs too
        armed.disarm(ArmEnd::Leave).send().await.ok();
        return Err(ArmRefused::Unguarded(why.clone()));
    }
    let every = armed.ping_every();
    let shared = Arc::new(Shared { armed: RwLock::new(Some(armed)), lost: Mutex::default() });
    let (asks, asked) = mpsc::channel(ASKED_MAX);
    let runtime = Handle::current();
    runtime.spawn(ends(shared.clone(), asked));
    Ok(ArmedLevel {
        arming: LevelArming { every, shared, asks, runtime },
        not_guarded: keeps_going.or(not_known),
        no_leave: no_leave(terms),
    })
}

/// Ends the arming as asked, unless nobody has it any more.
async fn ends(shared: Arc<Shared>, mut asked: mpsc::Receiver<Asked>) {
    while let Some(Asked { how, answer }) = asked.recv().await {
        let armed = shared.armed.write().await.take();
        let told = match armed {
            Some(armed) => armed.disarm(how).send().await.map_err(|e| reason(&e)),
            None => Err("the arming ended".to_owned()),
        };
        // an answer nobody waits for is dropped
        answer.send(told).ok();
    }
}

/// What `declared` says the device writes to `property` at `event`.
fn declared_at(declared: &[DeclaredSafe], event: SafeEvent, property: &[u32]) -> OwnValue {
    let its = |of: &&DeclaredSafe| of.event == event && is_at(&of.property, property);
    match declared.iter().find(its).map(|of| &of.value) {
        None => OwnValue::Nothing,
        Some(Ok(value)) => OwnValue::Value(value.bytes.clone()),
        Some(Err(why)) => OwnValue::NotKnown(why.why().to_owned()),
    }
}

/// The innermost level above `property` that says what happens to it, by the path of an array's element, with its ids.
fn level_above(root: &DynResource, property: &[u32]) -> Option<(Vec<u32>, DynResource)> {
    (1..property.len()).rev().find_map(|len| {
        let ids = property.get(..len)?;
        let level = root.descend(ids).ok()?;
        level.item()?.lifecycle(level.bundle())?;
        Some((ids.to_vec(), level))
    })
}

/// What the device behind `cmd` writes by itself to the property at `property`, ids from the root of its API; the error
/// says why it writes nothing there.
pub(super) fn own_values(cmd: &Commander, property: &[u32]) -> Result<OwnValues, String> {
    let root = DynResource::root(cmd.api().ok_or("it does not describe its API")?);
    let (level, resource) = level_above(&root, property).ok_or("its API declares nothing for the case that a program is gone")?;
    if !resource.can_arm() {
        return Err(ARMS_NONE.to_owned());
    }
    let declared = (level.len()..property.len())
        .rev()
        .find_map(|len| declared_safe(&root.descend(property.get(..len)?).ok()?).ok());
    let declared = declared.ok_or("what its API declares cannot be read")?;
    Ok(OwnValues {
        level,
        at_loss: declared_at(&declared, SafeEvent::Lost, property),
        at_close: declared_at(&declared, SafeEvent::Closed, property),
    })
}

/// Whether `path` leads to `property`, or to an element of it.
fn is_at(property: &DynResource, path: &[u32]) -> bool {
    let chain = property.index_chain();
    path.get(..chain.len())
        .is_some_and(|front| front.iter().copied().eq(chain.iter().map(|id| id.get().0)))
}

impl LevelArming {
    /// How often the device wants a ping.
    #[must_use]
    pub fn every(&self) -> Duration {
        self.every
    }

    /// Pings the device, without waiting for the answer: [Self::check] tells of a loss.
    pub fn ping(&self) {
        let shared = self.shared.clone();
        self.runtime.spawn(async move {
            if let Some(armed) = &*shared.armed.read().await
                && let Err(e) = armed.alive().await
            {
                shared.lose(armed, &e);
            }
        });
    }

    /// Whether the level is armed, as far as this app knows.
    ///
    /// # Errors
    ///
    /// Why it was lost.
    pub fn check(&self) -> Result<(), ArmLost> {
        // one that ends now says nothing new
        if let Ok(armed) = self.shared.armed.try_read()
            && let Some(armed) = armed.as_ref()
            && let Err(e) = armed.check()
        {
            self.shared.lose(armed, &e);
        }
        locked(&self.shared.lost).clone().map_or(Ok(()), Err)
    }

    /// Ends the arming: closed when the program is done, lost when the device has to do its part, left to keep the outputs.
    /// Asks at once, whether or not the answer is waited for.
    pub fn end(&self, how: ArmEnd) -> BoxFuture<'static, Result<(), String>> {
        let (answer, answered) = oneshot::channel();
        let sent = self.asks.try_send(Asked { how, answer }).map_err(|e| format!("the arming takes no more: {e}"));
        Box::pin(async move {
            sent?;
            answered.await.unwrap_or_else(|_gone| Err("the arming ended".to_owned()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::ww_api::prelude::UNib32;
    use wire_weaver_client::ww_arming::{EndRecord, Ended, Steps};
    use ww_lifecycle::ValueCount;
    use ww_si::Millis;

    #[test]
    fn a_silent_device_is_safe_only_where_its_outputs_do_not_go_on() {
        let silent = ArmingLoss::Silent { time: Millis::new(2_000) };
        assert!(is_set(&silent, false));
        assert!(!is_set(&silent, true), "a person let the outputs go on without a program");
    }

    #[test]
    fn an_end_with_outputs_kept_or_a_value_not_written_is_not_safe() {
        let end = |kept, failed| {
            ArmingLoss::Ended(EndRecord {
                why: Ended::TimeOver,
                done: true,
                kept,
                steps: Steps::Fine,
                failed: ValueCount::new(UNib32(failed)),
            })
        };
        assert!(is_set(&end(false, 0), false));
        assert!(!is_set(&end(true, 0), false));
        assert!(!is_set(&end(false, 1), false));
    }
}
