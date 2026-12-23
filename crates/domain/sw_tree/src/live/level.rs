//! The observed properties of one level as changes, with those the firmware does not serve told as missing.
//!
//! A device leaves a property it cannot read out of what it sends and says nothing of it: its API has the item, and
//! observing it is granted. So each property that sent no value yet is read once, one after the other and only while
//! no value waits: of a level whose values come at once that is one read at most.

use super::{Change, Level, lacking};
use crate::typed::{Device, Followed, full_name};
use core::future::poll_fn;
use core::task::{Context, Poll, ready};
use futures_lite::{Stream, StreamExt as _, stream};
use std::collections::BTreeSet;
use wire_weaver::call::{BoxFuture, Error, ErrorKind};

/// Reads the property of a name: whether the device serves it.
type Probe = Box<dyn Fn(String) -> BoxFuture<'static, Result<(), Error>> + Send>;

/// The changes of the properties of `level` that `device` has; the others go to `first` as missing.
pub(super) async fn observed(device: &Device, level: &Level, first: &mut Vec<Change>) -> Result<Option<stream::Boxed<Change>>, Error> {
    let (has, lacks): (Vec<_>, Vec<_>) = level.properties.iter().partition(|name| device.has(&full_name(&level.name, name)));
    first.extend(lacks.iter().map(|name| lacking(full_name(&level.name, name))));
    if has.is_empty() {
        return Ok(None);
    }
    let following = device.follow(&level.name, &has, level.mode).await?;
    let mut names: BTreeSet<_> = has.iter().map(|name| full_name(&level.name, name)).collect();
    for (name, why) in following.refused {
        names.remove(&name);
        first.push(Change::Missing(name, why));
    }
    let device = device.clone();
    let probe: Probe = Box::new(move |name| {
        let device = device.clone();
        Box::pin(async move { device.value(&name, false).await.map(drop) })
    });
    let watched = Watched::new(level.name.clone(), names, following.changes.boxed(), probe);
    Ok(Some(watched.changes().boxed()))
}

/// The observation of a level, and which of its properties sent no value yet.
struct Watched {
    level: String,
    /// The full names of the properties observed.
    names: BTreeSet<String>,
    /// Those without a value since the observation started or its link came back, and not read yet.
    silent: BTreeSet<String>,
    observation: stream::Boxed<Result<Followed, Error>>,
    probe: Probe,
    /// The read on its way.
    probed: Option<(String, BoxFuture<'static, Result<(), Error>>)>,
}

impl Watched {
    fn new(level: String, names: BTreeSet<String>, observation: stream::Boxed<Result<Followed, Error>>, probe: Probe) -> Self {
        Self {
            level,
            silent: names.clone(),
            names,
            observation,
            probe,
            probed: None,
        }
    }

    fn changes(mut self) -> impl Stream<Item = Change> + Send + 'static {
        let next = move |cx: &mut Context<'_>| self.poll_change(cx);
        stream::unfold(next, async |mut next| Some((poll_fn(&mut next).await?, next)))
    }

    /// The next value, or while none waits the next property found missing.
    fn poll_change(&mut self, cx: &mut Context<'_>) -> Poll<Option<Change>> {
        match self.observation.poll_next(cx) {
            Poll::Ready(change) => Poll::Ready(change.map(|change| {
                self.heard(&change);
                told(&self.level, change)
            })),
            Poll::Pending => self.poll_missing(cx).map(Some),
        }
    }

    /// Keeps which properties are silent up to date with `change`.
    fn heard(&mut self, change: &Result<Followed, Error>) {
        match change {
            Ok(Followed::Value(value)) => drop(self.silent.remove(&value.name)),
            Ok(Followed::Missed(_)) => {}
            // another firmware may run now
            Ok(Followed::Resumed) => (self.silent, self.probed) = (self.names.clone(), None),
            Ok(Followed::Disconnected | Followed::Ended) | Err(_) => (self.silent, self.probed) = (BTreeSet::new(), None),
        }
    }

    /// Reads the silent properties until one is not served. Pending for good once each has a value or was read.
    fn poll_missing(&mut self, cx: &mut Context<'_>) -> Poll<Change> {
        loop {
            let (name, read) = match &mut self.probed {
                Some(probed) => probed,
                None => {
                    let Some(name) = self.silent.first().cloned() else {
                        return Poll::Pending;
                    };
                    let read = (self.probe)(name.clone());
                    self.probed.insert((name, read))
                }
            };
            let answer = ready!(read.as_mut().poll(cx));
            let name = core::mem::take(name);
            self.probed = None;
            let is_silent = self.silent.remove(&name);
            // any other error may pass, and the device sends the value then
            if let Err(error) = answer
                && is_silent
                && error.kind() == ErrorKind::Unimplemented
            {
                return Poll::Ready(Change::Missing(name, error.to_string()));
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::Value;
    use futures_lite::future::block_on;
    use std::sync::{Arc, Mutex};

    /// What `vio.level` and `vio.target` tell when `observation` comes and a read answers `answer`, and what was read.
    fn watched(observation: Vec<Followed>, answer: fn() -> Result<(), Error>) -> (Vec<Change>, Vec<String>) {
        let read = Arc::new(Mutex::new(Vec::new()));
        let reads = read.clone();
        let probe: Probe = Box::new(move |name| {
            reads.lock().expect("no test panics here").push(name);
            Box::pin(core::future::ready(answer()))
        });
        let names = ["vio.level", "vio.target"].map(str::to_owned).into();
        let observation = stream::iter(observation).map(Ok).chain(stream::pending()).boxed();
        let mut changes = Watched::new("vio".to_owned(), names, observation, probe).changes().boxed();
        let told = block_on(async {
            let mut told = Vec::new();
            while let Some(Some(change)) = futures_lite::future::poll_once(changes.next()).await {
                told.push(change);
            }
            told
        });
        let read = read.lock().expect("no test panics here").clone();
        (told, read)
    }

    fn level() -> Value {
        Value::of("vio.level", None, &3_300_u16).expect("a number")
    }

    fn unserved() -> Result<(), Error> {
        Err(Error::unimplemented("not on this board"))
    }

    #[test]
    fn only_a_property_without_a_value_is_read() {
        let (told, read) = watched(vec![Followed::Value(level())], unserved);
        assert_eq!(read, ["vio.target"]);
        assert!(
            matches!(told.as_slice(), [Change::Value(_), Change::Missing(name, _)] if name == "vio.target"),
            "{told:?}"
        );
    }

    #[test]
    fn a_link_that_came_back_is_asked_anew() {
        let (told, read) = watched(vec![Followed::Value(level()), Followed::Disconnected, Followed::Resumed], unserved);
        assert_eq!(read, ["vio.level", "vio.target"]);
        assert_eq!(told.iter().filter(|change| matches!(change, Change::Missing(..))).count(), 2);
    }

    #[test]
    fn nothing_is_asked_of_a_device_that_left() {
        let (_, read) = watched(vec![Followed::Disconnected], unserved);
        assert_eq!(read, [""; 0]);
    }

    #[test]
    fn a_device_too_busy_to_answer_lacks_nothing() {
        let (told, read) = watched(Vec::new(), || Err(Error::unavailable("busy")));
        assert_eq!((told, read.len()), (Vec::new(), 2));
    }
}
