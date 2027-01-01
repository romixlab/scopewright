//! A host without an app, for the tests of a language and of what is built on it.

use crate::analysis::{Edge, Samples, Spend, Stats};
use crate::host::{Args, Call, Go, Host, HostError, Next, StreamId};
use crate::limits::Steps;
use crate::lock::locked;
use crate::names::Names;
use crate::table::Table;
use crate::value::Value;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use sw_script_api::{RunProgress, TextPlace};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_self::ApiBundleOwned;
use ww_si::{Count, Nanos};

/// The commands of the app without a device.
#[must_use]
pub fn fake_table() -> Table {
    let mut table = Table::default();
    table.add("", &[], &api());
    table
}

/// The model of the app's commands.
pub(crate) fn api() -> Arc<ApiBundleOwned> {
    let mut model = ApiBundleOwned::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE).expect("the bundle of sw_api decodes");
    ww_self::generics::prepare(&mut model).expect("its generics instantiate");
    Arc::new(model)
}

/// What a [FakeHost] saw and answers.
#[derive(Debug, Default)]
struct Seen {
    calls: Vec<Call>,
    answers: BTreeMap<String, VecDeque<Result<Value, HostError>>>,
    streams: BTreeMap<StreamId, VecDeque<Value>>,
    items: BTreeMap<String, VecDeque<Value>>,
    lines: Vec<String>,
    progress: Option<RunProgress>,
    at: Option<TextPlace>,
    steps: Steps,
    stop_after: Option<Steps>,
    now: i64,
    is_ending: bool,
}

/// A [Host] that notes each call and answers from a list. Its time moves only with a sleep.
#[derive(Debug)]
pub struct FakeHost {
    table: Arc<Table>,
    names: Arc<Names>,
    seen: Mutex<Seen>,
}

impl Default for FakeHost {
    fn default() -> Self {
        Self::new(fake_table())
    }
}

impl FakeHost {
    /// A host with the commands of `table`.
    #[must_use]
    pub fn new(table: Table) -> Self {
        Self {
            names: Arc::new(Names::of(&table)),
            table: Arc::new(table),
            seen: Mutex::default(),
        }
    }

    /// Answers the next call of `path` with `answer`; one without an answer gets [Value::Unit].
    pub fn answer(&self, path: &str, answer: Result<Value, HostError>) {
        locked(&self.seen).answers.entry(path.to_owned()).or_default().push_back(answer);
    }

    /// Gives `items` to the next stream opened at `path`.
    pub fn stream(&self, path: &str, items: impl IntoIterator<Item = Value>) {
        locked(&self.seen).items.insert(path.to_owned(), items.into_iter().collect());
    }

    /// Stops the script once it computed `steps`.
    pub fn stop_after(&self, steps: Steps) {
        locked(&self.seen).stop_after = Some(steps);
    }

    /// The calls so far.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        locked(&self.seen).calls.clone()
    }

    /// The lines printed so far.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        locked(&self.seen).lines.clone()
    }

    /// The progress last said.
    #[must_use]
    pub fn progress_said(&self) -> Option<RunProgress> {
        locked(&self.seen).progress
    }

    /// The place last said.
    #[must_use]
    pub fn place(&self) -> Option<TextPlace> {
        locked(&self.seen).at
    }
}

impl Host for FakeHost {
    fn names(&self) -> Arc<Names> {
        self.names.clone()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let mut seen = locked(&self.seen);
        seen.calls.push(call.clone());
        if self.table.find(&call.path).is_none() {
            return Err(HostError::Failed(format!("`{}` names no command", call.path)));
        }
        seen.answers.get_mut(&call.path).and_then(VecDeque::pop_front).unwrap_or(Ok(Value::Unit))
    }

    fn open(&self, path: &str, _args: &Args) -> Result<StreamId, HostError> {
        let mut seen = locked(&self.seen);
        let items = seen.items.remove(path).ok_or_else(|| HostError::Failed(format!("`{path}` has no items here")))?;
        let id = StreamId(u32::try_from(seen.streams.len()).unwrap_or(u32::MAX));
        seen.streams.insert(id, items);
        Ok(id)
    }

    fn next(&self, stream: StreamId, _until: Option<SessionTime>) -> Result<Next, HostError> {
        let item = locked(&self.seen).streams.get_mut(&stream).and_then(VecDeque::pop_front);
        Ok(item.map_or(Next::Ended, Next::Item))
    }

    fn close(&self, stream: StreamId) {
        locked(&self.seen).streams.remove(&stream);
    }

    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(locked(&self.seen).now))
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        let mut seen = locked(&self.seen);
        seen.now = seen.now.max(at.raw());
        Ok(())
    }

    fn print(&self, text: &str) {
        locked(&self.seen).lines.push(text.to_owned());
    }

    fn progress(&self, progress: RunProgress) {
        locked(&self.seen).progress = Some(progress);
    }

    fn at(&self, place: TextPlace) {
        locked(&self.seen).at = Some(place);
    }

    fn step(&self, steps: Steps) -> Go {
        let mut seen = locked(&self.seen);
        seen.steps = Steps::new(seen.steps.get().saturating_add(steps.get()));
        let is_over = seen.stop_after.is_some_and(|stop| seen.steps >= stop);
        if is_over && !seen.is_ending { Go::End } else { Go::On }
    }

    fn ending(&self) {
        locked(&self.seen).is_ending = true;
    }
}

/// A series in memory.
#[derive(Debug, Clone, Default)]
pub struct FakeSamples {
    /// The symbol of its unit.
    pub unit: String,
    /// Its samples, in time order.
    pub samples: Vec<(SessionTime, f64)>,
}

impl FakeSamples {
    /// Counts a look at each sample.
    fn pay(&self, spend: Spend<'_>) -> bool {
        spend(Steps::new(self.samples.len() as u64))
    }

    fn within(&self, from: SessionTime, to: SessionTime) -> impl Iterator<Item = (SessionTime, f64)> {
        self.samples.iter().copied().filter(move |(at, _)| (from.raw()..to.raw()).contains(&at.raw()))
    }
}

impl Samples for FakeSamples {
    fn span(&self) -> Option<(SessionTime, SessionTime)> {
        Some((self.samples.first()?.0, self.samples.last()?.0))
    }

    fn unit(&self) -> &str {
        &self.unit
    }

    fn stats(&self, from: SessionTime, to: SessionTime, spend: Spend<'_>) -> Option<Stats> {
        if !self.pay(spend) {
            return None;
        }
        let values: Vec<f64> = self.within(from, to).map(|(_, value)| value).collect();
        let count = u32::try_from(values.len()).ok().filter(|count| *count > 0)?;
        let mean = values.iter().sum::<f64>() / f64::from(count);
        let apart: f64 = values.iter().map(|value| (value - mean).powi(2)).sum();
        Some(Stats {
            min: values.iter().copied().fold(f64::INFINITY, f64::min),
            max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            mean,
            count: Count::new(count.into()),
            deviation: (count > 1).then(|| (apart / f64::from(count - 1)).sqrt()),
        })
    }

    fn edges(&self, (from, to): (SessionTime, SessionTime), level: f64, max: usize, spend: Spend<'_>) -> Vec<Edge> {
        if !self.pay(spend) {
            return Vec::new();
        }
        let samples: Vec<_> = self.within(from, to).collect();
        let crossing = |pair: &[(SessionTime, f64)]| match pair {
            [(_, before), (at, after)] if (*before < level) != (*after < level) => Some(Edge { at: *at, rising: *after >= level }),
            _ => None,
        };
        samples.windows(2).filter_map(crossing).take(max).collect()
    }
}
