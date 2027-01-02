//! The keep rules of the tracks recorded (REC-27), as the store of a session applies them.
//!
//! The project says which track has which rule; [Keeps] is that, at hand where a run is written and where a decoder reads. A track
//! with a rule is added to its run in pieces of its own, as the store lets go of whole pieces. Each decoder that reads it is a
//! [judge](Judge) of it from the track's first item on, also before the decoder has begun on the run: so nothing goes that it has
//! not read.

mod reader;

pub use reader::{Found, KeepReader};

use eventfull_core::{
    AroundWhat, CallOwned, KEEP_MARGIN_MAX, KeepAround, KeepOnDisk, KeepRule, KeepWindow, OnHungJudge, OnKeptFull, RunId, SetKeepRule,
    TrackId,
};
use eventfull_store::describe::track_def_id;
use eventfull_store::{Judge, Store, StoreError};
use logweaver_marks::Text;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_items::keep_rule::{
    StoredKeepAroundOwned, StoredKeepDisk, StoredKeepFull, StoredKeepHung, StoredKeepItemsOwned, TrackKeepRuleOwned,
};
use ww_si::exact_units::{Bytes, Nanos};
use ww_tape::{TrackDefOwned, TrackKindOwned};

/// Says whether a track is one that a decoder reads.
pub type ReadsTrack = Arc<dyn Fn(&TrackDefOwned) -> bool + Send + Sync>;

/// What a decoder reads.
#[derive(Clone)]
pub enum Reads {
    /// The tracks of a run that this says yes to.
    Tracks(ReadsTrack),
    /// What the decoder of this role writes, so it waits for all that one reads.
    Of(String),
}

impl core::fmt::Debug for Reads {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Tracks(_) => f.write_str("Tracks"),
            Self::Of(role) => f.debug_tuple("Of").field(role).finish(),
        }
    }
}

/// A decoder attached that reads what is recorded.
#[derive(Debug, Clone)]
struct Attached {
    /// The name of its judges.
    name: String,
    reads: Reads,
}

/// A judge that waits for its decoder to begin on the run.
#[derive(Debug)]
struct Early {
    at: (RunId, TrackId),
    /// The role of the decoder.
    role: String,
    judge: Judge,
}

#[derive(Debug, Default)]
struct State {
    rules: BTreeMap<TrackId, Arc<TrackKeepRuleOwned>>,
    /// By role: `decoder-1`.
    attached: BTreeMap<String, Attached>,
    /// The tracks in pieces of their own of the runs written: those a rule can let go of.
    alone: Vec<(RunId, TrackId)>,
    early: Vec<Early>,
}

/// The keep rules of a session's tracks and the decoders that read these, shared by all that hold its captures.
#[derive(Debug, Clone, Default)]
pub struct Keeps(Arc<Mutex<State>>);

/// The rule as the store takes it; a choice that a newer version saved stands for the first of its kind.
///
/// The store is told of errors and warnings of every decoder: a decoder of a program keeps around its own by that. An entry for
/// the items of one kind, of one track or for markers stays with the app, as the store knows none of these.
pub fn store_rule(rule: &TrackKeepRuleOwned) -> KeepRule {
    let mut held = KeepRule {
        window: KeepWindow {
            // one below zero is refused where it is set, and read from a file it is no bound
            age: rule.age.and_then(|age| u64::try_from(age.get()).ok()).map(Nanos::new),
            bytes: rule.bytes.map(|bytes| Bytes::new(bytes.get())),
        },
        wait_max: Bytes::new(rule.wait_max.get()),
        kept_max: Bytes::new(rule.kept_max.get()),
        hung: match rule.hung {
            StoredKeepHung::DropAndTell | StoredKeepHung::Unknown(_) => OnHungJudge::DropAndTell,
            StoredKeepHung::StopRecording => OnHungJudge::StopRecording,
        },
        full: match rule.full {
            StoredKeepFull::KeepFirst | StoredKeepFull::Unknown(_) => OnKeptFull::KeepFirst,
            StoredKeepFull::KeepNewest => OnKeptFull::KeepNewest,
        },
        overview: rule.overview,
        disk: match rule.disk {
            StoredKeepDisk::KeptWhileRecording | StoredKeepDisk::Unknown(_) => KeepOnDisk::KeptWhileRecording,
            StoredKeepDisk::Nothing => KeepOnDisk::Nothing,
            StoredKeepDisk::Everything => KeepOnDisk::Window,
        },
        around: Default::default(),
    };
    for around in rule.around.iter().filter_map(store_around) {
        // both take as many, so none is left out
        if held.around.push(around).is_err() {
            break;
        }
    }
    held
}

/// `around` as the store takes it; `None` for one that the app alone keeps to.
fn store_around(around: &StoredKeepAroundOwned) -> Option<KeepAround> {
    let what = match around.items {
        _ if around.on.is_some() => return None,
        StoredKeepItemsOwned::Errors => AroundWhat::Errors,
        StoredKeepItemsOwned::Warnings => AroundWhat::Warnings,
        StoredKeepItemsOwned::Kind(_) | StoredKeepItemsOwned::Markers | StoredKeepItemsOwned::Unknown(_) => return None,
    };
    // an older version saved longer margins than the store takes; one below zero is none
    let margin = |time: i64| Nanos::new(u64::try_from(time).unwrap_or(0).min(KEEP_MARGIN_MAX.get()));
    Some(KeepAround { what, before: margin(around.before.get()), after: margin(around.after.get()) })
}

/// Whether a rule can let go of a track such as `def`: one of events, samples or a bank of signals, not of values that hold until the next.
pub fn takes_rule(def: &TrackDefOwned) -> bool {
    def.repeat.state().is_none() && matches!(def.kind, TrackKindOwned::Events(_) | TrackKindOwned::Series(_) | TrackKindOwned::Levels(_))
}

impl Keeps {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rule of `track`.
    pub fn rule(&self, track: TrackId) -> Option<Arc<TrackKeepRuleOwned>> {
        self.state().rules.get(&track).cloned()
    }

    /// Whether `track` of `run` is in pieces of its own, so that a rule takes effect on it while `run` is written.
    pub fn is_alone(&self, at: (RunId, TrackId)) -> bool {
        self.state().alone.contains(&at)
    }

    /// The runs that have `track` in pieces of its own, the oldest first.
    pub fn runs_of(&self, track: TrackId) -> Vec<RunId> {
        self.state().alone.iter().filter(|(_, of)| *of == track).map(|(run, _)| *run).collect()
    }

    /// Takes `rules` for those of the project, and has `store` apply them to the tracks it writes that they can take effect on.
    ///
    /// # Errors
    ///
    /// The first refusal of the store; the other tracks have their rules then.
    pub fn follow(&self, store: &Store, rules: BTreeMap<TrackId, TrackKeepRuleOwned>) -> Result<(), StoreError> {
        let begun = self.state().alone.clone();
        let (alone, ended): (Vec<_>, Vec<_>) = begun.into_iter().partition(|(run, _)| store.is_written(*run));
        let gone: Vec<Early> = {
            let mut state = self.state();
            state.rules = rules.into_iter().map(|(track, rule)| (track, Arc::new(rule))).collect();
            state.alone.retain(|at| !ended.contains(at));
            state.early.extract_if(.., |early| ended.contains(&early.at)).collect()
        };
        gone.into_iter().for_each(|early| early.judge.finished());
        let mut failed = Ok(());
        for at in alone {
            failed = failed.and(self.apply(store, at));
        }
        failed
    }

    /// Has `store` hold the track `at` by its rule as it is now.
    fn apply(&self, store: &Store, (run, track): (RunId, TrackId)) -> Result<(), StoreError> {
        let wanted = self.rule(track).map(|rule| store_rule(&rule));
        let has = store.run_state(run).and_then(|state| state.keep.rule(track).map(|since| since.rule.clone()));
        if wanted == has {
            return Ok(());
        }
        match wanted {
            Some(rule) => store.set_keep_rule(None, (run, track), rule).map(|_| ()),
            None => store.call(CallOwned::SetKeepRule(SetKeepRule { run, track, rule: None })).map(|_| ()),
        }
    }

    /// The track `def` was added to `run` of `store` in pieces of its own: its rule holds from its first item, and every decoder
    /// that reads it is a judge of it.
    ///
    /// # Errors
    ///
    /// The refusal of the rule by the store.
    pub fn begun(&self, store: &Store, (run, def): (RunId, &TrackDefOwned)) -> Result<(), StoreError> {
        let at = (run, track_def_id(def));
        let readers = {
            let mut state = self.state();
            if !state.alone.contains(&at) {
                state.alone.push(at);
            }
            state.readers_of(def)
        };
        self.apply(store, at)?;
        for (role, name) in readers {
            match store.add_judge(at, &name) {
                Ok(judge) => self.state().early.push(Early { at, role, judge }),
                Err(error) => not_waited_for(&name, &error),
            }
        }
        Ok(())
    }

    /// The decoders attached that read the track `def`, or what is made of it, by the name of their judges.
    pub fn names_of_readers(&self, def: &TrackDefOwned) -> Vec<String> {
        self.state().readers_of(def).into_iter().map(|(_, name)| name).collect()
    }

    /// The decoder `role`, its judges named `name`, reads `reads` from now on: what is recorded waits for it.
    pub fn attach(&self, role: &str, name: &str, reads: Reads) {
        let attached = Attached { name: name.to_owned(), reads };
        self.state().attached.insert(role.to_owned(), attached);
    }

    /// The decoder `role` reads nothing more: no data of `store` waits for it, nor for one that read for it and failed.
    pub fn detach(&self, store: &Store, role: &str) {
        let (attached, early, alone) = {
            let mut state = self.state();
            let Some(attached) = state.attached.remove(role) else { return };
            let early: Vec<Early> = state.early.extract_if(.., |early| early.role == role).collect();
            (attached, early, state.alone.clone())
        };
        early.into_iter().for_each(|early| early.judge.finished());
        for at in alone {
            let lost = store
                .keep_now(at)
                .is_some_and(|now| now.judges.iter().any(|judge| judge.name == attached.name && judge.is_lost));
            if !lost {
                continue;
            }
            match store.add_judge(at, &attached.name) {
                Ok(judge) => judge.finished(),
                Err(error) => not_waited_for(&attached.name, &error),
            }
        }
    }

    /// The judge of the track `at` in `store` that speaks for the decoder `role`: the one that waited for it since the track began,
    /// else a new one. `None` when the store takes none, which the log tells.
    pub fn judge(&self, store: &Store, at: (RunId, TrackId), (role, name): (&str, &str)) -> Option<Judge> {
        let waited = {
            let mut state = self.state();
            let found = state.early.iter().position(|early| early.at == at && early.role == role);
            found.map(|found| state.early.swap_remove(found).judge)
        };
        if waited.is_some() {
            return waited;
        }
        store.add_judge(at, name).inspect_err(|error| not_waited_for(name, error)).ok()
    }
}

impl State {
    /// The decoders that read the track `def`, or what is made of it: role and name of each.
    fn readers_of(&self, def: &TrackDefOwned) -> Vec<(String, String)> {
        let reads = |attached: &Attached| {
            let mut reads = &attached.reads;
            // no chain is longer than there are decoders
            for _ in 0..=self.attached.len() {
                match reads {
                    Reads::Tracks(takes) => return takes(def),
                    Reads::Of(role) => match self.attached.get(role) {
                        Some(before) => reads = &before.reads,
                        None => return false,
                    },
                }
            }
            false
        };
        let all = self.attached.iter().filter(|(_, attached)| reads(attached));
        all.map(|(role, attached)| (role.clone(), attached.name.clone())).collect()
    }
}

/// Whether `store` keeps its data in memory alone.
pub fn in_memory(store: &Store) -> bool {
    store.memory_held().is_some() && !is_spilled(store)
}

#[cfg(not(target_arch = "wasm32"))]
fn is_spilled(store: &Store) -> bool {
    store.spilled_to().is_some()
}

/// The browser has no file to move to.
#[cfg(target_arch = "wasm32")]
fn is_spilled(_store: &Store) -> bool {
    false
}

/// The data of a track does not wait for the decoder `name`, because of `error`: it may go before it is read.
fn not_waited_for(name: &str, error: &StoreError) {
    logweaver_marks::warn!(
        name: "keep.not_waited",
        "data under a keep rule does not wait for {reader}: {error}",
        reader: str = clip(name),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The start of `text` that leaves a mark room for an error.
fn clip(text: &str) -> &str {
    /// Most bytes of a name in a mark.
    const NAME_MAX: usize = 48;
    text.get(..text.floor_char_boundary(NAME_MAX)).unwrap_or(text)
}
