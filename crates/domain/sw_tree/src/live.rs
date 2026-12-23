//! What a panel knows of its device, kept up to date.
//!
//! A [Model] is plain data. Its [Plan] names what it wants of the device; [changes] observes and reads that, and
//! [Live::take] puts each value into the model. An item the firmware lacks fails nothing: it is in [Live::missing]
//! with the reason, and its field of the model stays empty.

use crate::typed::{Device, Followed, Value, full_name, item};
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_lite::{Stream, StreamExt as _, stream};
use std::collections::BTreeMap;
use std::future::Future;
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::observe::ObserveMode;
use wire_weaver::stream::Positioned;
use ww_si::units::Item;
use ww_si::{Count, Micros, Millis};

/// A device's state as one panel shows it: plain data, each field empty until its first value.
pub trait Model: Default + Send + 'static {
    /// How often what the plan reads and calls is read again; `None` for once, and after each request of the panel.
    const READ_EVERY: Option<Millis<u32>> = None;

    /// What the model wants of `device`.
    ///
    /// # Errors
    ///
    /// When the device has to be asked for the plan, such as for the pins of a bank, and refuses.
    fn plan(device: &Device) -> impl Future<Output = Result<Plan, Error>> + Send;

    /// Takes `value`, one of what [Self::plan] named.
    ///
    /// # Errors
    ///
    /// When the value is of another type than the model reads it as.
    fn take(&mut self, value: &Value) -> Result<(), Error>;

    /// Learns that `items` of the stream `name` were lost before the next one: a log says so, a count goes on. For
    /// observed properties `name` is their level, and their newest values still come.
    fn missed(&mut self, _name: &str, _items: Count<Item, u64>) {}
}

/// How an item of a plan is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Once {
    /// A property.
    Read,
    /// A method without arguments.
    Call,
}

/// The properties of one level that are observed together.
#[derive(Debug, Clone)]
struct Level {
    name: String,
    properties: Vec<String>,
    mode: ObserveMode,
}

/// What a [Model] wants of its device: observed properties, streams, and what is read once.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    levels: Vec<Level>,
    streams: Vec<String>,
    once: Vec<(String, Once)>,
}

impl Plan {
    /// A plan that wants nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Observes the properties `names` of `level` (`""` for the root), each change at most every `min`.
    #[must_use]
    pub fn follow(self, level: &str, names: &[&str], min: Millis<u32>) -> Self {
        self.follow_as(level, names, ObserveMode::OnChange { min: micros(min) })
    }

    /// Observes the properties `names` of `level` as [Self::follow] does, and at least every `max` even unchanged: for
    /// a value that is drawn over time.
    #[must_use]
    pub fn follow_beating(self, level: &str, names: &[&str], (min, max): (Millis<u32>, Millis<u32>)) -> Self {
        self.follow_as(level, names, ObserveMode::OnChangeOrBeat { min: micros(min), max: micros(max) })
    }

    fn follow_as(mut self, level: &str, names: &[&str], mode: ObserveMode) -> Self {
        let properties = names.iter().map(|&name| name.to_owned()).collect();
        self.levels.push(Level { name: level.to_owned(), properties, mode });
        self
    }

    /// Reads the property `name` when the device comes up and after each request.
    #[must_use]
    pub fn read(mut self, name: impl Into<String>) -> Self {
        self.once.push((name.into(), Once::Read));
        self
    }

    /// Calls the method `name`, which takes no arguments, when the device comes up and after each request.
    #[must_use]
    pub fn call(mut self, name: impl Into<String>) -> Self {
        self.once.push((name.into(), Once::Call));
        self
    }

    /// Follows the items of the counted or reliable stream `name`, which takes no arguments.
    #[must_use]
    pub fn open(mut self, name: impl Into<String>) -> Self {
        self.streams.push(name.into());
        self
    }
}

/// `time` in the unit an observation is asked in, at its largest where it is longer than that holds.
fn micros(time: Millis<u32>) -> Micros<u32> {
    Micros::new(time.get().saturating_mul(1_000))
}

/// One change of what a panel follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The device is reached and its plan made: values follow, the model starts anew.
    Up,
    /// A value of an item of the plan.
    Value(Value),
    /// The item cannot be had, with the reason.
    Missing(String, String),
    /// Items of the stream were lost on the way, or updates of the level's observed properties.
    Missed(String, Count<Item, u64>),
    /// The link went down: the values so far are old.
    Disconnected,
    /// The link is back: the observed values follow, what is read once is due again.
    Resumed,
    /// The device is gone: nothing follows.
    Ended,
    /// The device could not be followed, with the reason: nothing follows.
    Failed(String),
}

/// What `M` wants of `device`, from now on: [Change::Up], then the values.
pub fn changes<M: Model>(device: Device) -> impl Stream<Item = Change> + Send + 'static {
    stream::once_future(async move {
        match start::<M>(&device).await {
            Ok(changes) => changes,
            Err(error) => stream::once(Change::Failed(error.to_string())).boxed(),
        }
    })
    .flatten()
}

/// The changes of the plan of `M`: what is observed and streamed is open before the rest is read, so nothing falls
/// between the two.
async fn start<M: Model>(device: &Device) -> Result<stream::Boxed<Change>, Error> {
    let plan = M::plan(device).await?;
    let mut first = vec![Change::Up];
    let mut parts = Vec::new();
    for level in &plan.levels {
        parts.extend(observed(device, level, &mut first).await?);
    }
    for name in &plan.streams {
        parts.extend(streamed(device, name, &mut first).await);
    }
    first.extend(read(device, &plan).await);
    Ok(stream::iter(first).chain(joined(parts)).boxed())
}

/// Reads again what the plan of `M` reads and calls; nothing when `device` refuses the plan, whose observation tells
/// why.
pub async fn read_again<M: Model>(device: &Device) -> Vec<Change> {
    match M::plan(device).await {
        Ok(plan) => read(device, &plan).await,
        Err(_) => Vec::new(),
    }
}

/// The changes of the properties of `level` that `device` has; the others go to `first` as missing.
async fn observed(device: &Device, level: &Level, first: &mut Vec<Change>) -> Result<Option<stream::Boxed<Change>>, Error> {
    let (has, lacks): (Vec<_>, Vec<_>) = level.properties.iter().partition(|name| device.has(&full_name(&level.name, name)));
    first.extend(lacks.iter().map(|name| lacking(full_name(&level.name, name))));
    if has.is_empty() {
        return Ok(None);
    }
    let following = device.follow(&level.name, &has, level.mode).await?;
    first.extend(following.refused.into_iter().map(|(name, why)| Change::Missing(name, why)));
    let level = level.name.clone();
    Ok(Some(following.changes.map(move |change| told(&level, change)).boxed()))
}

/// The items of the stream `name`; one that does not open goes to `first` as missing.
async fn streamed(device: &Device, name: &str, first: &mut Vec<Change>) -> Option<stream::Boxed<Change>> {
    if !device.has(name) {
        first.push(lacking(name.to_owned()));
        return None;
    }
    match device.items(name, Vec::new()).await {
        Ok(items) => Some(positioned(name.to_owned(), items)),
        Err(error) => {
            first.push(Change::Missing(name.to_owned(), error.to_string()));
            None
        }
    }
}

/// The items of the stream `name` as changes.
fn positioned(name: String, items: ItemStream<Positioned<Vec<u8>>>) -> stream::Boxed<Change> {
    let changes = items.filter_map(move |next| match next {
        Ok(Positioned::Item { t, value, .. }) => Some(Change::Value(item(&name, t, value))),
        Ok(Positioned::Gap { units, .. }) => Some(Change::Missed(name.clone(), Count::new(units))),
        Ok(_) => None,
        // the other streams go on
        Err(error) => Some(Change::Missing(name.clone(), error.to_string())),
    });
    changes.boxed()
}

/// What `plan` reads and calls, each a value or missing.
async fn read(device: &Device, plan: &Plan) -> Vec<Change> {
    let mut read = Vec::with_capacity(plan.once.len());
    for (name, once) in &plan.once {
        if !device.has(name) {
            read.push(lacking(name.clone()));
            continue;
        }
        read.push(match device.value(name, *once == Once::Call).await {
            Ok(value) => Change::Value(value),
            Err(error) => Change::Missing(name.clone(), error.to_string()),
        });
    }
    read
}

/// The item `name` that the device's API has not.
fn lacking(name: String) -> Change {
    Change::Missing(name, "this firmware does not have it".to_owned())
}

/// A change of the observation of `level`, or the error that ends it.
fn told(level: &str, change: Result<Followed, Error>) -> Change {
    match change {
        Ok(Followed::Value(value)) => Change::Value(value),
        Ok(Followed::Missed(updates)) => Change::Missed(level.to_owned(), updates),
        Ok(Followed::Disconnected) => Change::Disconnected,
        Ok(Followed::Resumed) => Change::Resumed,
        Ok(Followed::Ended) => Change::Ended,
        Err(error) => Change::Failed(error.to_string()),
    }
}

/// The items of `parts` as they come; over once every part is. A plan without parts stays open.
fn joined(mut parts: Vec<stream::Boxed<Change>>) -> stream::Boxed<Change> {
    if parts.is_empty() {
        return stream::pending().boxed();
    }
    let mut from = 0;
    let next = move |cx: &mut Context<'_>| poll_parts(&mut parts, &mut from, cx);
    stream::unfold(next, async |mut next| Some((poll_fn(&mut next).await?, next))).boxed()
}

/// The next item of any of `parts`, the part at `from` asked first, so a busy one never holds the others back.
fn poll_parts(parts: &mut Vec<stream::Boxed<Change>>, from: &mut usize, cx: &mut Context<'_>) -> Poll<Option<Change>> {
    let mut asked = 0;
    while asked < parts.len() {
        let at = (*from + asked) % parts.len();
        match parts[at].poll_next(cx) {
            Poll::Ready(Some(change)) => {
                *from = at + 1;
                return Poll::Ready(Some(change));
            }
            Poll::Ready(None) => drop(parts.remove(at)),
            Poll::Pending => asked += 1,
        }
    }
    if parts.is_empty() { Poll::Ready(None) } else { Poll::Pending }
}

/// Where a panel stands with its device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    /// Nothing is read yet.
    #[default]
    Reading,
    /// The values are the device's own.
    Live,
    /// The device was there and is not now: the values are old.
    Away,
    /// No device has the role.
    Absent,
    /// The device could not be followed, with the reason.
    Failed(String),
}

/// A model with its link, and what of its plan cannot be had.
#[derive(Debug, Default)]
pub struct Live<M> {
    /// The last values.
    pub model: M,
    /// Where the panel stands with the device.
    pub link: Link,
    missing: BTreeMap<String, String>,
}

impl<M: Model> Live<M> {
    /// Takes `change` into the model.
    pub fn take(&mut self, change: Change) {
        match change {
            Change::Up => *self = Self { link: Link::Live, ..Self::default() },
            Change::Value(value) => match self.model.take(&value) {
                Ok(()) => drop(self.missing.remove(&value.name)),
                Err(error) => drop(self.missing.insert(value.name, error.to_string())),
            },
            Change::Missing(name, why) => drop(self.missing.insert(name, why)),
            Change::Missed(name, items) => self.model.missed(&name, items),
            Change::Resumed => self.link = Link::Live,
            Change::Disconnected | Change::Ended => self.gone(),
            Change::Failed(why) => self.link = Link::Failed(why),
        }
    }

    /// The device is not there: values it gave stay, as old ones.
    pub fn gone(&mut self) {
        self.link = match self.link {
            Link::Live | Link::Away => Link::Away,
            Link::Reading | Link::Absent | Link::Failed(_) => Link::Absent,
        };
    }

    /// Why the item `name` of the plan cannot be had; `None` for one that can.
    pub fn missing(&self, name: &str) -> Option<&str> {
        self.missing.get(name).map(String::as_str)
    }

    /// Every item of the plan that cannot be had, with the reason.
    pub fn all_missing(&self) -> impl Iterator<Item = (&str, &str)> {
        self.missing.iter().map(|(name, why)| (name.as_str(), why.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use wire_weaver::stream::{Cause, Run};

    /// The name of a dongle.
    #[derive(Debug, Default)]
    struct Name(Option<String>, Vec<(String, Count<Item, u64>)>);

    impl Model for Name {
        async fn plan(_device: &Device) -> Result<Plan, Error> {
            Ok(Plan::new().read("name"))
        }

        fn take(&mut self, value: &Value) -> Result<(), Error> {
            self.0 = Some(value.read()?);
            Ok(())
        }

        fn missed(&mut self, name: &str, items: Count<Item, u64>) {
            self.1.push((name.to_owned(), items));
        }
    }

    fn named(name: &str) -> Change {
        Change::Value(Value::of("name", None, &name.to_owned()).expect("a short text"))
    }

    #[test]
    fn the_values_of_a_device_that_left_stay() {
        let mut live = Live::<Name>::default();
        live.gone();
        assert_eq!(live.link, Link::Absent, "nothing had the role");
        for change in [Change::Up, named("bench 3"), Change::Disconnected] {
            live.take(change);
        }
        assert_eq!((live.model.0.as_deref(), &live.link), (Some("bench 3"), &Link::Away));
        live.take(Change::Up);
        assert_eq!((live.model.0.as_deref(), &live.link), (None, &Link::Live), "another device may be there now");
    }

    #[test]
    fn an_item_is_missing_until_it_has_a_value() {
        let mut live = Live::<Name>::default();
        live.take(lacking("name".to_owned()));
        assert_eq!(live.missing("name"), Some("this firmware does not have it"));
        live.take(named("bench 3"));
        assert_eq!(live.all_missing().count(), 0);
    }

    #[test]
    fn a_model_learns_which_stream_lost_items() {
        let gap = Positioned::Gap { run: Run::Live, at: 3, units: 4, cause: Cause::Device };
        let items: ItemStream<Positioned<Vec<u8>>> = stream::iter([Ok(gap)]).boxed();
        let mut live = Live::<Name>::default();
        for change in block_on(positioned("log".to_owned(), items).collect::<Vec<_>>()) {
            live.take(change);
        }
        assert_eq!(live.model.1, [("log".to_owned(), Count::new(4))]);
    }

    #[test]
    fn parts_are_joined_in_turn_until_all_end() {
        let part = |name: &str, count| stream::iter(vec![named(name); count]).boxed();
        let all: Vec<_> = block_on(joined(vec![part("a", 3), part("b", 1)]).collect());
        assert_eq!(all, [named("a"), named("b"), named("a"), named("a")]);
    }
}
