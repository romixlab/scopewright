//! [FakeBench]: a fourth fake device, a bench whose supply and motor a program can hold, which tells what it did to
//! protect itself and takes a person's choices as `ww_lifecycle::LifecycleInfo`.
//!
//! That trait names no local form, so the fake answers its paths by hand, by the names in its own model.

use crate::meter::changes;
use std::sync::{Arc, OnceLock};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, decode_args, encode, no_item, not_done};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::observe::{LocalObservation, ObserveProperty, ObserveRefusal};
use wire_weaver::shrink_wrap::UNib32;
use ww_api::prelude::*;
use ww_lifecycle::{
    ChoiceError, Event, HoldTime, LastActionOwned, LevelChoiceOwned, LevelChoicesOwned, OpenHoldOwned, Outcome, PathId, StoreState,
    ValueCount, WithoutHost,
};
use ww_self::{ApiBundleOwned, ApiItemKindOwned};

ww_codegen!(crate::bench::FakeBenchApi, bundle = "no_docs");

/// A bench.
#[ww_api_root]
pub trait FakeBenchApi {
    /// What it did to protect itself.
    ww_impl!(lifecycle: ww_lifecycle::LifecycleInfo);
    /// Its supplies, which may keep going without a host.
    #[lifecycle(hold = optional, time = "2 s", time_max = "5 s", keep_going = allowed)]
    ww_impl!(supply[]: BenchOutputApi);
    /// Its motor, which has to be held and always stops.
    #[lifecycle(hold = required, time = "500 ms", time_max = "1 s")]
    ww_impl!(motor: BenchOutputApi);
}

/// An output that is on or off.
#[ww_trait]
#[effect(actuate)]
pub trait BenchOutputApi {
    /// Whether it is on.
    #[safe(false)]
    property!(rw enabled: bool);
}

/// The shortest ping time the bench takes.
const TIME_MIN: HoldTime = HoldTime::new(UNib32(50));

/// How long ago the last action of [action] was.
const AGO: HoldTime = HoldTime::new(UNib32(180_000));

/// The path of a level from its ids and indices.
pub fn path_ids(ids: &[u32]) -> Vec<PathId> {
    ids.iter().map(|id| PathId::new(UNib32(*id))).collect()
}

/// `event` on `level`, held by `who`, 3 minutes ago, with every safe value written.
pub fn action((event, level): (Event, &[PathId]), who: &str, outcome: Outcome) -> LastActionOwned {
    LastActionOwned::Action {
        event,
        level: level.to_vec(),
        who: who.to_owned(),
        ago: AGO,
        outcome,
        failed: ValueCount::new(UNib32(0)),
    }
}

/// What the fake holds.
#[derive(Debug)]
struct State {
    last: watch::Sender<LastActionOwned>,
    holds: watch::Sender<Vec<OpenHoldOwned>>,
    choices: watch::Sender<LevelChoicesOwned>,
}

impl Default for State {
    fn default() -> Self {
        let [supply, motor] = FakeBench::levels(&api());
        let choice = |level, time_default, time_max, keep_going_allowed| LevelChoiceOwned {
            level,
            time_default: HoldTime::new(UNib32(time_default)),
            time_max: HoldTime::new(UNib32(time_max)),
            time_min: None,
            keep_going_allowed,
            time: None,
            without_host: WithoutHost::Stop,
        };
        let levels = vec![choice(supply, 2_000, 5_000, true), choice(motor, 500, 1_000, false)];
        Self {
            last: watch::Sender::new(LastActionOwned::NothingSinceStart),
            holds: watch::Sender::new(Vec::new()),
            choices: watch::Sender::new(LevelChoicesOwned { stored: StoreState::Loaded, levels }),
        }
    }
}

impl State {
    /// Takes a choice as the device side of the trait does: the first reason against it, or nothing changed but this.
    fn set_level(&self, (level, time, without_host): (Vec<PathId>, Option<HoldTime>, WithoutHost)) -> Result<(), ChoiceError> {
        let mut choices = self.choices.borrow().clone();
        if choices.stored != StoreState::Loaded {
            return Err(ChoiceError::StoreUnreadable);
        }
        let choice = choices.levels.iter_mut().find(|choice| choice.level == level).ok_or(ChoiceError::NoSuchLevel)?;
        if without_host == WithoutHost::KeepGoing && !choice.keep_going_allowed {
            return Err(ChoiceError::KeepGoingNotAllowed);
        }
        let (min, max) = (TIME_MIN, choice.time_max);
        if time.is_some_and(|time| !(min.get().0..=max.get().0).contains(&time.get().0)) {
            return Err(ChoiceError::TimeOutOfRange { min, max });
        }
        (choice.time, choice.without_host) = (time, without_host);
        self.choices.send_replace(choices);
        Ok(())
    }

    /// What counts for the level at `level` now: the time chosen, and what it does without a host.
    fn choice(&self, level: &[PathId]) -> (Option<HoldTime>, WithoutHost) {
        let choices = self.choices.borrow();
        let of = choices.levels.iter().find(|choice| choice.level == level);
        // of a level it lacks: the choice itself is refused then
        of.map_or((None, WithoutHost::Stop), |choice| (choice.time, choice.without_host))
    }

    fn set_time(&self, (level, time): (Vec<PathId>, Option<HoldTime>)) -> Result<(), ChoiceError> {
        let (_, without_host) = self.choice(&level);
        self.set_level((level, time, without_host))
    }

    fn set_without_host(&self, level: Vec<PathId>, without_host: WithoutHost) -> Result<(), ChoiceError> {
        let (time, _) = self.choice(&level);
        self.set_level((level, time, without_host))
    }

    fn reset_levels(&self) {
        self.choices.send_modify(|choices| {
            choices.stored = StoreState::Loaded;
            for choice in &mut choices.levels {
                (choice.time, choice.without_host) = (None, WithoutHost::Stop);
            }
        });
    }
}

/// The state as [BenchByPath] serves it.
struct Served(Arc<State>);

/// The lifecycle level of the bench by path.
struct BenchByPath {
    served: Served,
    api: Arc<ApiBundleOwned>,
}

impl BenchByPath {
    fn new(served: Served) -> Self {
        Self { served, api: api() }
    }

    fn with_api(self, api: Arc<ApiBundleOwned>) -> Self {
        Self { api, ..self }
    }

    /// The name of the item `id` of the lifecycle level; `None` for one the model leaves out.
    fn name(&self, id: u32) -> Option<&str> {
        let level = self.api.root.items.iter().find(|item| item.ident == "lifecycle")?;
        if let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &level.kind
            && omitted.contains(&UNib32(id))
        {
            return None;
        }
        let item = level.get_as_level(&self.api).ok()?.items.iter().find(|item| item.id.0 == id)?;
        Some(item.ident.as_str())
    }

    /// The id of the lifecycle level.
    fn level_id(&self) -> Option<u32> {
        self.api.root.items.iter().find(|item| item.ident == "lifecycle").map(|item| item.id.0)
    }

    fn observe(&self, properties: Vec<ObserveProperty>) -> PathAnswer {
        let state = &self.served.0;
        let mut observed = LocalObservation::new();
        for property in properties {
            let index = property.index;
            if !observed.is_first(index) || !observed.takes(property) {
                continue;
            }
            match self.name(index) {
                Some("last_action") => observed.add(index, changes(&state.last)),
                Some("open_holds") => observed.add(index, changes(&state.holds)),
                Some("levels") => observed.add(index, changes(&state.choices)),
                _ => observed.refuse(index, ObserveRefusal::NotObservable),
            }
        }
        PathAnswer::Observed(observed.finish())
    }

    fn answer(&self, path: &[u32], op: PathOp) -> Result<PathAnswer, Error> {
        let (level, item) = match path {
            [level] => (*level, None),
            [level, item] => (*level, self.name(*item)),
            _ => return Err(no_item(path)),
        };
        if Some(level) != self.level_id() {
            return Err(no_item(path));
        }
        let Some(item) = item else {
            return match op {
                PathOp::Observe(properties) if path.len() == 1 => Ok(self.observe(properties)),
                _ => Err(no_item(path)),
            };
        };
        self.serve(item, op, path).map(PathAnswer::Bytes)
    }

    /// Reads or calls the `item` of the lifecycle level, which lies at `path`.
    fn serve(&self, item: &str, op: PathOp, path: &[u32]) -> Result<Vec<u8>, Error> {
        let state = &self.served.0;
        match (item, op) {
            (item, PathOp::Call(args)) => state.call(item, &args).unwrap_or_else(|| Err(not_done(&PathOp::Call(args), path))),
            ("last_action", PathOp::Read) => encode(&*state.last.borrow()),
            ("open_holds", PathOp::Read) => encode(&*state.holds.borrow()),
            ("levels", PathOp::Read) => encode(&*state.choices.borrow()),
            (_, op) => Err(not_done(&op, path)),
        }
    }
}

impl State {
    /// Does the method `item` with `args`; `None` when it is none of the level.
    fn call(&self, item: &str, args: &[u8]) -> Option<Result<Vec<u8>, Error>> {
        Some(match item {
            "set_level" => decode_args(args).and_then(|args| encode(&self.set_level(args))),
            "set_time" => decode_args(args).and_then(|args| encode(&self.set_time(args))),
            "stop_without_host" => decode_args(args).and_then(|level| encode(&self.set_without_host(level, WithoutHost::Stop))),
            "keep_going_without_host" => decode_args(args).and_then(|level| encode(&self.set_without_host(level, WithoutHost::KeepGoing))),
            "reset_levels" => {
                self.reset_levels();
                Ok(Vec::new())
            }
            _ => return None,
        })
    }
}

impl ByPath for BenchByPath {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(self.api.clone())
    }

    fn request<'a>(&'a self, _cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(core::future::ready(self.answer(path, op)))
    }
}

/// A fake bench in memory that serves the lifecycle level of [FakeBenchApi] with its model, as a mount backend.
pub struct FakeBench {
    by_path: BenchByPath,
    state: Arc<State>,
}

fake_device!(FakeBench, BenchByPath, Served, api);

impl FakeBench {
    /// A bench whose firmware tells its last action alone: it leaves the optional groups of the trait out.
    pub fn without_groups() -> Self {
        Self::leaving_out(|name| name != "last_action")
    }

    /// A bench with older firmware: `set_level` takes both parts of a choice at once, and no method takes one alone.
    pub fn choosing_at_once() -> Self {
        Self::leaving_out(|name| ["set_time", "stop_without_host", "keep_going_without_host"].contains(&name))
    }

    /// A bench whose firmware leaves out the items of its lifecycle level that `is_out` names.
    fn leaving_out(is_out: impl Fn(&str) -> bool) -> Self {
        Self::with_model(|model| {
            let at = |model: &ApiBundleOwned| model.root.items.iter().position(|item| item.ident == "lifecycle");
            let at = at(model).expect("the bench has it");
            let level = model.root.items[at].get_as_level(model).expect("a trait");
            let ids = level.items.iter().filter(|item| is_out(&item.ident)).map(|item| item.id).collect();
            if let ApiItemKindOwned::Trait { omitted, .. } = &mut model.root.items[at].kind {
                *omitted = Some(ids);
            }
        })
    }

    /// The paths of `supply[1]` and of `motor` in `model`.
    pub fn levels(model: &ApiBundleOwned) -> [Vec<PathId>; 2] {
        let id = |name: &str| model.root.items.iter().find(|item| item.ident == name).expect("a level of the bench").id.0;
        [path_ids(&[id("supply"), 1]), path_ids(&[id("motor")])]
    }

    /// Did `last` just now.
    pub fn acts(&self, last: LastActionOwned) {
        self.state.last.send_replace(last);
    }

    /// `who` has the level at `level`, and nobody any other. As older firmware, it does not tell since when.
    pub fn is_held(&self, level: &[PathId], who: &str) {
        self.is_taken(level, who, None);
    }

    /// `who` armed the level at `level` as long as `ago`, and nobody any other.
    pub fn is_armed(&self, level: &[PathId], who: &str, ago: HoldTime) {
        self.is_taken(level, who, Some(ago));
    }

    fn is_taken(&self, level: &[PathId], who: &str, ago: Option<HoldTime>) {
        let time = HoldTime::new(UNib32(2_000));
        self.state
            .holds
            .send_replace(vec![OpenHoldOwned { level: level.to_vec(), who: who.to_owned(), time, ago }]);
    }

    /// Whether its store can be read.
    pub fn set_store(&self, stored: StoreState) {
        self.state.choices.send_modify(|choices| choices.stored = stored);
    }

    /// What counts for `supply[1]` and for `motor`: the ping time chosen and what each does without a host.
    pub fn chosen(&self) -> Vec<(Option<HoldTime>, WithoutHost)> {
        self.state.choices.borrow().levels.iter().map(|choice| (choice.time, choice.without_host)).collect()
    }
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    crate::cached_api(&API, &FAKE_BENCH_API_BUNDLE)
}
