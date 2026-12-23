//! The host of a run: each call of a script as a call of the command API.

use crate::api::{Api, Items};
use crate::host::{Args, Call, Go, Host, HostError, StreamId};
use crate::limits::{Limits, Steps};
use crate::lock::locked;
use crate::run::{Run, Time};
use crate::table::Table;
use crate::value::Value;
use core::fmt;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use sw_script_api::{RunProgress, ScriptRunStateOwned, TextPlace};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Most streams a script has open at once.
const STREAMS_MAX: usize = 32;

/// The open streams of a run; one that is waited on is out of the map.
#[derive(Default)]
struct Streams {
    open: BTreeMap<StreamId, Items>,
    last: u32,
}

/// The [Host] of a run: the command API through its gate.
pub struct RunHost {
    run: Arc<Run>,
    api: Api,
    table: Arc<Table>,
    time: Arc<dyn Time>,
    limits: Limits,
    streams: Mutex<Streams>,
}

impl RunHost {
    /// The host of `run`, which calls `api`.
    pub(crate) fn new(run: Arc<Run>, (api, table): (Api, Arc<Table>), time: Arc<dyn Time>, limits: Limits) -> Self {
        Self { run, api, table, time, limits, streams: Mutex::default() }
    }

    /// Waits for `future` on this thread, shown as `state`, unless the script is to end first.
    fn wait<T>(&self, state: ScriptRunStateOwned, future: impl Future<Output = T>) -> Result<T, HostError> {
        self.run.control.hold();
        if self.run.control.is_over(&*self.time) {
            return Err(HostError::Stopped);
        }
        let before = self.show(state);
        let done = async { Some(future.await) };
        let over = async {
            self.run.control.over(&*self.time).await;
            None
        };
        let done = futures_lite::future::block_on(futures_lite::future::or(done, over));
        self.show(before);
        done.ok_or(HostError::Stopped)
    }

    /// Shows `state` and answers the one before.
    fn show(&self, state: ScriptRunStateOwned) -> ScriptRunStateOwned {
        let mut before = ScriptRunStateOwned::Computing;
        self.run.change(|shown| before = core::mem::replace(&mut shown.state, state));
        before
    }
}

/// The state of a run that waits for the answer of `path`.
fn calling(path: &str) -> ScriptRunStateOwned {
    MaxLen::new(path.to_owned()).map_or(ScriptRunStateOwned::Waiting, |path| ScriptRunStateOwned::Calling { path })
}

fn failed(error: impl fmt::Display) -> HostError {
    HostError::Failed(error.to_string())
}

impl Host for RunHost {
    fn table(&self) -> &Arc<Table> {
        &self.table
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let value = self.wait(calling(&call.path), self.api.call(&self.table, call))?.map_err(failed)?;
        locked(&self.run.shown).left_on.did(&call.path, &call.op, &self.table);
        Ok(value)
    }

    fn open(&self, path: &str, args: &Args) -> Result<StreamId, HostError> {
        if locked(&self.streams).open.len() >= STREAMS_MAX {
            return Err(HostError::Failed(format!("a script has at most {STREAMS_MAX} streams open")));
        }
        let items = self.wait(calling(path), self.api.open(&self.table, path, args))?.map_err(failed)?;
        let mut streams = locked(&self.streams);
        streams.last += 1;
        let id = StreamId(streams.last);
        streams.open.insert(id, items);
        Ok(id)
    }

    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Option<Value>, HostError> {
        let Some(mut items) = locked(&self.streams).open.remove(&stream) else {
            return Err(HostError::Failed("the stream is closed".to_owned()));
        };
        let item = async {
            match until {
                Some(until) => {
                    let late = async {
                        self.time.sleep_until(until).await;
                        Ok(None)
                    };
                    futures_lite::future::or(items.next(), late).await
                }
                None => items.next().await,
            }
        };
        let item = self.wait(ScriptRunStateOwned::Waiting, item);
        locked(&self.streams).open.insert(stream, items);
        item?.map_err(failed)
    }

    fn close(&self, stream: StreamId) {
        let closed = locked(&self.streams).open.remove(&stream);
        drop(closed);
    }

    fn now(&self) -> SessionTime {
        self.time.now()
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        self.wait(ScriptRunStateOwned::Waiting, self.time.sleep_until(at))
    }

    fn print(&self, text: &str) {
        let now = self.time.now();
        self.run.change(|shown| shown.output.print(now, text));
    }

    fn progress(&self, progress: RunProgress) {
        self.run.change(|shown| shown.progress = Some(progress));
    }

    fn at(&self, place: TextPlace) {
        // looked at with the next change: a running line needs no event of its own
        locked(&self.run.shown).at = Some(place);
    }

    fn step(&self, steps: Steps) -> Go {
        {
            let mut shown = locked(&self.run.shown);
            shown.steps = Steps::new(shown.steps.get().saturating_add(steps.get()));
        }
        self.run.control.hold();
        if self.run.control.is_over(&*self.time) { Go::End } else { Go::On }
    }

    fn ending(&self) {
        let length = i64::from(self.limits.end_max.get()) * 1_000_000;
        let end = SessionTime::new(Nanos::new(self.time.now().raw().saturating_add(length)));
        self.run.control.ends_at(end);
        self.show(ScriptRunStateOwned::Ending);
    }
}
