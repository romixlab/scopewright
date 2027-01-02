//! The history of a project (DATA-12): its steps by every actor, the newest first, and which of them a caller's undo and redo
//! reach.
//!
//! An undo and a redo are no steps: they say whether the step they name is in force. What the app itself records is none either.

use crate::page::short;
use crate::told::told;
use core::cmp::Reverse;
use eventfull_core::{
    Actor, CallOwned, EntryRef, EntryTrack, FactRef, ProjectModel, ProjectRef, Redo, Undo, UndoKinds, UndoStep, eventfull_time::Tick,
};
use eventfull_store::{CallMadeError, Store, StoreError};
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::{ActorId, WallTime};
use sw_session_api::{STEPS_PAGE_MAX, StepInfoOwned, StepPageOwned, StepStays};
use ww_api::prelude::MaxLen;
use ww_si::units::Entry;
use ww_si::{Count, Nanos};

/// Most entries of a project looked through for its steps, those of its own track first; older ones are not told.
const LOOKED_MAX: Count<Entry, u32> = Count::new(65_536);
/// Most undos and redos followed to the change they lead to.
const TURNS_MAX: Count<Entry, u32> = Count::new(1024);

/// Who asks for the history.
#[derive(Clone, Copy, Debug)]
pub struct AsksSteps {
    /// The caller, whose own steps undo and redo turn.
    pub me: ActorId,
    /// The app, whose own entries are no steps.
    pub app: ActorId,
    /// The kinds of changes that the caller's undo and redo step over.
    pub over: UndoKinds,
}

/// Why the history is not told.
#[derive(Debug)]
pub enum StepsError {
    /// The project has no such step.
    Unknown,
    /// The store does not read, as that of a project open to read only.
    Store(StoreError),
}

impl core::fmt::Display for StepsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Unknown => "the project has no such step",
            Self::Store(_) => "the history of the project does not read",
        })
    }
}

impl core::error::Error for StepsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Unknown => None,
            Self::Store(error) => Some(error),
        }
    }
}

/// Whether the caller can go to a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MayGo {
    /// The project is there already.
    There,
    /// Undos of the caller lead there.
    Back,
    /// Redos of the caller lead there.
    Forward,
    /// It stays as it is, for this reason.
    No(StepStays),
}

/// The history of `store` as `asks` sees it, the newest step first, from the one before `before` on.
///
/// # Errors
///
/// [StepsError::Unknown] for a `before` that is no step of it, and [StepsError::Store] when the store does not read.
pub fn steps(store: &Store, asks: AsksSteps, before: Option<EntryRef>) -> Result<StepPageOwned, StepsError> {
    let all = look(store, asks)?;
    let from = match before {
        None => 0,
        Some(before) => {
            let at = all.iter().position(|step| step.at == before);
            at.ok_or(StepsError::Unknown)?.saturating_add(1)
        }
    };
    let page: Vec<StepInfoOwned> = all.iter().skip(from).take(STEPS_PAGE_MAX).map(|step| info(store, step)).collect();
    let left_out = all.len().saturating_sub(from).saturating_sub(page.len());
    let next = page.last().filter(|_| left_out > 0).map(|last| last.entry);
    Ok(StepPageOwned {
        steps: MaxLen::new(page).expect("taken up to STEPS_PAGE_MAX"),
        left_out: Count::new(left_out as u64),
        next,
    })
}

/// Whether the caller of `asks` can go to its step `to`, or before all of its steps with `None`.
///
/// # Errors
///
/// As [steps], for a `to` that is no step.
pub fn may_go(store: &Store, asks: AsksSteps, to: Option<EntryRef>) -> Result<MayGo, StepsError> {
    let all = look(store, asks)?;
    let here = all.iter().position(|step| step.is_here);
    let Some(to) = to else {
        return Ok(if here.is_some() { MayGo::Back } else { MayGo::There });
    };
    let at = all.iter().position(|step| step.at == to).ok_or(StepsError::Unknown)?;
    let step = &all[at];
    Ok(match step.stays {
        Some(why) if !step.can_go() => MayGo::No(why),
        // nothing newer is left to undo
        _ if step.is_in_force && here.is_none_or(|here| here >= at) => MayGo::There,
        _ if step.is_in_force => MayGo::Back,
        _ => MayGo::Forward,
    })
}

/// One step, without its words.
struct Step {
    at: EntryRef,
    by: ActorId,
    wall: Tick,
    is_mine: bool,
    is_in_force: bool,
    is_here: bool,
    stays: Option<StepStays>,
}

impl Step {
    fn can_go(&self) -> bool {
        self.is_mine && self.stays != Some(StepStays::Final) && (self.is_in_force || self.stays.is_none())
    }
}

fn info(store: &Store, step: &Step) -> StepInfoOwned {
    StepInfoOwned {
        entry: step.at,
        did: short(&told(store, step.at).did),
        by: step.by,
        by_name: store.actor_name(step.by).map(|name| short(&name)),
        at: WallTime::new(Nanos::new(step.wall.0)),
        is_in_force: step.is_in_force,
        is_here: step.is_here,
        can_go: step.can_go(),
        stays: step.stays,
    }
}

/// Every step of `store`, the newest first.
fn look(store: &Store, asks: AsksSteps) -> Result<Vec<Step>, StepsError> {
    // a project just opened reads its older entries once it is asked for one of them, and the model alone does not ask
    let first = EntryRef::Project(ProjectRef { project: store.project().id(), ordinal: 0 });
    drop(store.project().call_of(first));
    // the model is read as a call is made, and no call is
    let actor = Actor { id: asks.me, session: 0 };
    match store.call_made_as(actor, |model, _| Err::<CallOwned, _>(of_model(model, asks))) {
        Err(CallMadeError::Maker(steps)) => Ok(steps),
        Err(CallMadeError::Store(error)) => Err(StepsError::Store(error)),
        Ok(_) => unreachable!("the maker gives no call"),
    }
}

/// An entry as the walk through a project finds it.
struct Seen {
    at: EntryRef,
    by: ActorId,
    wall: Tick,
    is_in_force: bool,
    kinds: UndoKinds,
    what: What,
}

/// What an entry is to the history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    /// A change.
    Step,
    /// A change that nothing takes back.
    Final,
    /// The undo of this change.
    Undo(EntryRef),
}

fn of_model(model: &ProjectModel, asks: AsksSteps) -> Vec<Step> {
    let seen = walk(model, asks.app);
    let reach = Reach::of(model, &seen, asks);
    let steps = seen.iter().filter(|seen| !matches!(seen.what, What::Undo(_)));
    steps
        .map(|seen| Step {
            at: seen.at,
            by: seen.by,
            wall: seen.wall,
            is_mine: seen.by == asks.me,
            is_in_force: seen.is_in_force,
            is_here: reach.here == Some(seen.at),
            stays: reach.stays(seen, asks),
        })
        .collect()
}

/// The steps of `model` and the undos among its entries, the newest first. Those of one track keep their order, also where
/// the clock of the PC was set back.
fn walk(model: &ProjectModel, app: ActorId) -> Vec<Seen> {
    let runs = model.state.runs.keys().copied().map(EntryTrack::Facts);
    let mut left = LOOKED_MAX.get();
    let mut all = Vec::new();
    for track in core::iter::once(EntryTrack::Project).chain(runs) {
        let mut newer: Option<Tick> = None;
        for at in back_from(model.next_ref(track)) {
            let Some(after) = left.checked_sub(1) else { break };
            left = after;
            let Some(mut seen) = seen(model, app, at) else { continue };
            seen.wall = newer.map_or(seen.wall, |newer| seen.wall.min(newer));
            newer = Some(seen.wall);
            all.push(seen);
        }
    }
    all.sort_by_key(|seen| Reverse(seen.wall));
    all
}

/// The entries of a track before `next`, the newest first.
fn back_from(next: EntryRef) -> impl Iterator<Item = EntryRef> {
    let end = match next {
        EntryRef::Project(at) => at.ordinal,
        EntryRef::Fact(at) => at.ordinal,
    };
    (0..end).rev().map(move |ordinal| match next {
        EntryRef::Project(at) => EntryRef::Project(ProjectRef { ordinal, ..at }),
        EntryRef::Fact(at) => EntryRef::Fact(FactRef { ordinal, ..at }),
    })
}

/// The entry `at` of `model`, if it is a step or an undo of an actor. One whose call a compact let go of tells nothing.
fn seen(model: &ProjectModel, app: ActorId, at: EntryRef) -> Option<Seen> {
    let call = model.call_of(at)?;
    let by = model.actor_of(at)?;
    let kinds = model.undo_kinds(at);
    let what = match call {
        CallOwned::Redo(_) => return None,
        CallOwned::Undo(_) => What::Undo(turned(model, at)?),
        CallOwned::Compact(_) | CallOwned::Prune(_) | CallOwned::PruneTrack(_) => What::Final,
        _ if by == app || kinds.is_empty() => return None,
        _ => What::Step,
    };
    Some(Seen {
        at,
        by,
        wall: model.wall_of(at)?,
        is_in_force: model.in_force(at),
        kinds,
        what,
    })
}

/// The change that the undo or redo at `at` turned; a revert is one.
fn turned(model: &ProjectModel, at: EntryRef) -> Option<EntryRef> {
    let mut at = at;
    for _ in 0..TURNS_MAX.get() {
        match model.call_of(at)? {
            CallOwned::Undo(Undo { of }) | CallOwned::Redo(Redo { of }) => at = *of,
            _ => return Some(at),
        }
    }
    None
}

/// What the caller's undo and redo reach.
struct Reach {
    /// The change that the next undo takes back.
    here: Option<EntryRef>,
    /// The changes that redos bring back one after another.
    redone: BTreeSet<EntryRef>,
    /// Whether there is a redo at all.
    has_redo: bool,
    /// Those that the next undo and the next redo leave, as what they need is gone.
    lost: BTreeSet<EntryRef>,
}

impl Reach {
    fn of(model: &ProjectModel, seen: &[Seen], asks: AsksSteps) -> Self {
        let undo = model.undo_step(asks.me, asks.over);
        let redo = model.redo_step(asks.me, asks.over);
        let left = |step: &UndoStep| -> Vec<EntryRef> {
            let lost = step.stepped_over.iter().filter(|at| !model.undo_kinds(**at).is_stepped_over_by(asks.over));
            lost.filter_map(|at| turned(model, *at)).collect()
        };
        Self {
            here: undo.as_ref().and_then(|step| step.call.of()),
            redone: redone(seen, asks),
            has_redo: redo.is_some(),
            lost: undo.iter().chain(&redo).flat_map(left).collect(),
        }
    }

    /// Why the caller's undo and redo leave `seen`; `None` when one of them turns it.
    fn stays(&self, seen: &Seen, asks: AsksSteps) -> Option<StepStays> {
        if seen.what == What::Final {
            return Some(StepStays::Final);
        }
        if seen.by != asks.me {
            return Some(StepStays::NotYours);
        }
        if seen.kinds.is_stepped_over_by(asks.over) {
            return Some(StepStays::SteppedOver);
        }
        let has_turn = if seen.is_in_force {
            self.here.is_some()
        } else if self.redone.contains(&seen.at) {
            self.has_redo
        } else {
            return Some(StepStays::NoRedo);
        };
        (!has_turn || self.lost.contains(&seen.at)).then_some(StepStays::DataGone)
    }
}

/// The changes that redos of the caller bring back one after another, by `seen`, the newest entry first. A redo reaches an undo
/// while no change of the caller in force is newer, and a change brought back is one.
fn redone(seen: &[Seen], asks: AsksSteps) -> BTreeSet<EntryRef> {
    let places: BTreeMap<EntryRef, usize> = seen.iter().enumerate().map(|(place, seen)| (seen.at, place)).collect();
    let mut redone = BTreeSet::new();
    let mut newest_back = usize::MAX;
    let mine = seen.iter().enumerate().filter(|(_, seen)| seen.by == asks.me && seen.is_in_force);
    for (place, seen) in mine.filter(|(_, seen)| !seen.kinds.is_stepped_over_by(asks.over)) {
        match seen.what {
            What::Final => {}
            What::Undo(of) if place < newest_back => {
                redone.insert(of);
                newest_back = newest_back.min(places.get(&of).copied().unwrap_or(usize::MAX));
            }
            What::Undo(_) | What::Step => break,
        }
    }
    redone
}
