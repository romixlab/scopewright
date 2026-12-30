//! The host of a run: each call of a script as a call of the command API.

use crate::api::{Api, CallFailed, Items};
use crate::clean_up::{CleansUp, Done};
use crate::end::{Written, is_off};
use crate::host::{Args, Call, Go, Host, HostError, Next, Op, StreamId};
use crate::limits::{Limits, Steps};
use crate::lock::locked;
use crate::names::Names;
use crate::pace::{Pace, Turn};
use crate::run::{AtEnd, Run, Time};
use crate::safe::Safe;
use crate::table::Table;
use crate::value::Value;
use core::cell::Cell;
use core::fmt;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use sw_script_api::{RunProgress, ScriptRunStateOwned, TextPlace};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Most streams a script has open at once.
const STREAMS_MAX: usize = 32;
/// Shortest time between two reads of the commands, in nanoseconds.
const TABLE_EVERY: i64 = 1_000_000_000;
/// Longest text of an error said in the output, in bytes.
const WHY_MAX: usize = 256;

/// The open streams of a run; one that is waited on is out of the map.
#[derive(Default)]
struct Streams {
    open: BTreeMap<StreamId, Items>,
    last: u32,
}

/// The commands as last read, and when they were read again.
struct Known {
    table: Arc<Table>,
    names: Arc<Names>,
    again: Option<SessionTime>,
    /// A device refused a request since it has another API now: they are read anew before the next one goes out.
    is_stale: bool,
}

/// The [Host] of a run: the command API through its gate.
pub struct RunHost {
    pub(crate) run: Arc<Run>,
    api: Api,
    known: Mutex<Known>,
    pub(crate) time: Arc<dyn Time>,
    limits: Limits,
    cleans_up: Option<Arc<dyn CleansUp>>,
    pace: Option<Arc<Pace>>,
    done: Mutex<Done>,
    /// The safe values the app could not set.
    pub(crate) unset: Mutex<Vec<String>>,
    streams: Mutex<Streams>,
}

impl RunHost {
    /// The host of `run`, which calls `api`, within `limits`, and says to `cleans_up` which calls take back what the
    /// run did. `pace` holds it to its share of the processor.
    pub(crate) fn new(
        run: Arc<Run>,
        (api, table): (Api, Arc<Table>),
        (limits, cleans_up): (Limits, Option<Arc<dyn CleansUp>>),
        pace: Option<Arc<Pace>>,
    ) -> Self {
        let names = Arc::new(Names::of(&table));
        let known = Mutex::new(Known { table, names, again: None, is_stale: false });
        let time = run.time.clone();
        Self {
            run,
            api,
            known,
            time,
            limits,
            cleans_up,
            pace,
            done: Mutex::default(),
            unset: Mutex::default(),
            streams: Mutex::default(),
        }
    }

    pub(crate) fn table(&self) -> Arc<Table> {
        locked(&self.known).table.clone()
    }

    /// Notes when `error` says that a device or its firmware changed. The refused call is not made again.
    fn notes_change(&self, error: &CallFailed) {
        if error.is_changed() {
            locked(&self.known).is_stale = true;
        }
    }

    /// Reads the commands anew where a device changed since they were read, before the script's next request.
    fn catches_up(&self) -> Result<(), HostError> {
        if !locked(&self.known).is_stale {
            return Ok(());
        }
        // when they cannot be read the old ones stay, and the device refuses what was built from them
        if let Ok(table) = self.wait(ScriptRunStateOwned::Waiting, self.api.table())? {
            self.knows(table);
        }
        Ok(())
    }

    /// Takes `table` as the commands there are now.
    fn knows(&self, table: Table) {
        let names = Arc::new(Names::of(&table));
        let mut known = locked(&self.known);
        (known.table, known.names, known.is_stale) = (Arc::new(table), names, false);
    }

    /// Waits for `future` on this thread, shown as `state`, unless the script is to end first.
    pub(crate) fn wait<T>(&self, state: ScriptRunStateOwned, future: impl Future<Output = T>) -> Result<T, HostError> {
        self.wait_or(state, future, || {})
    }

    /// [Self::wait], which calls `at_stop` when the script is to end before `future` is ready, while that still stands.
    fn wait_or<T>(&self, state: ScriptRunStateOwned, future: impl Future<Output = T>, at_stop: impl FnOnce()) -> Result<T, HostError> {
        self.begins()?;
        self.rests();
        self.hold();
        self.keep_pace();
        if self.run.control.is_over(&*self.time) {
            return Err(HostError::Stopped);
        }
        let before = self.show(state);
        let done = async { Some(future.await) };
        let over = async {
            self.run.control.over(&*self.time).await;
            at_stop();
            None
        };
        let done = futures_lite::future::block_on(futures_lite::future::or(futures_lite::future::or(done, over), self.tends()));
        self.show(before);
        // paused during the wait: the script goes on when it is let go
        self.hold();
        if let Some(pace) = &self.pace {
            pace.computes(self.time.now());
        }
        done.ok_or(HostError::Stopped)
    }

    /// Waits until the run is let go, where it stands ready for its time (SCR-13). All the script asks of its host does so
    /// first, and only what it computes by itself goes on.
    fn begins(&self) -> Result<(), HostError> {
        if self.run.control.wait_for_go() {
            Ok(())
        } else {
            Err(HostError::Stopped)
        }
    }

    /// The script waits from now on, for a command or a time.
    fn rests(&self) {
        if let Some(pace) = &self.pace {
            pace.rests(self.time.now(), false);
        }
    }

    /// A script that is paused does no work.
    pub(crate) fn stands_still(&self) {
        if let Some(pace) = self.pace.as_ref().filter(|_| self.run.control.is_paused()) {
            pace.rests(self.time.now(), true);
        }
    }

    /// Holds the script while it is above its share of the processor, and stops it once it passed a limit.
    fn keep_pace(&self) {
        let Some(pace) = &self.pace else { return };
        loop {
            match pace.turn(self.time.now()) {
                Turn::On => return,
                Turn::End => return self.run.control.stop(),
                Turn::Hold(until) => {
                    pace.rests(self.time.now(), true);
                    let over = self.run.control.over(&*self.time);
                    futures_lite::future::block_on(futures_lite::future::or(self.time.sleep_until(until), over));
                    if self.run.control.is_over(&*self.time) {
                        return;
                    }
                }
            }
        }
    }

    /// Does `call`, and says so before it when it takes back what the run did: that much a run may still do once its
    /// rights ended.
    fn act_or_take_back(&self, call: &Call) -> Result<Value, HostError> {
        let before = locked(&self.run.shown).left_on.before(&call.path).cloned();
        let is_back = locked(&self.done).takes_back(&call.path, &call.op, before.as_ref());
        let cleans_up = self.cleans_up.as_ref().filter(|_| is_back);
        if let Some(cleans_up) = cleans_up {
            cleans_up.cleans_up(Some(&call.path));
        }
        let answer = self.act(call);
        if let Some(cleans_up) = cleans_up {
            cleans_up.cleans_up(None);
        }
        answer
    }

    /// Does `call`, and notes what it did and what it leaves on.
    fn act(&self, call: &Call) -> Result<Value, HostError> {
        let table = self.table();
        // whether the call went on its way, and whether it still waited for the person's yes when the run was stopped
        let (sent, asked) = (Cell::new(false), Cell::new(false));
        let calls = async {
            sent.set(true);
            self.api.call(&table, call).await
        };
        let is_asking = || matches!(locked(&self.run.shown).state, ScriptRunStateOwned::Asking { .. });
        let answer = self.wait_or(calling(&call.path), calls, || asked.set(is_asking()));
        if let Ok(Err(error)) = &answer {
            self.notes_change(error);
        }
        match &answer {
            Ok(Ok(_)) => {
                let mut shown = locked(&self.run.shown);
                shown.left_on.did(&call.path, &call.op, &table);
                shown.safe.did(&call.path, &call.op);
                drop(shown);
                locked(&self.done).did(&call.path, &call.op, &table);
            }
            // a stopped call may have reached the device all the same, but for one that nobody had allowed yet
            Err(_) if sent.get() && !asked.get() => self.may_have_done(call, &table),
            // so may one whose answer was lost
            Ok(Err(error)) if error.may_have_been_done() => self.may_have_done(call, &table),
            Ok(Err(_)) | Err(_) => {}
        }
        answer?.map_err(failed)
    }

    /// Notes that `call` may have reached the device.
    fn may_have_done(&self, call: &Call, table: &Table) {
        let mut shown = locked(&self.run.shown);
        shown.left_on.may_have_done(&call.path, &call.op, table);
        shown.safe.did(&call.path, &call.op);
        drop(shown);
        locked(&self.done).may_have_done(&call.path, &call.op, table);
    }

    /// Reads the value of `path` before the run writes it first.
    fn keep_before(&self, path: &str) -> Result<(), HostError> {
        if !locked(&self.run.shown).left_on.wants(path) {
            return Ok(());
        }
        let read = Call { path: path.to_owned(), op: Op::Read };
        let before = match self.act(&read) {
            Ok(value) => Ok(value),
            // the write was meant for the device as it was
            Err(refused) if locked(&self.known).is_stale => return Err(refused),
            Err(HostError::Failed(why)) => Err(why),
            Err(HostError::Stopped) => return Err(HostError::Stopped),
        };
        locked(&self.run.shown).left_on.was(path, before);
        Ok(())
    }

    /// What the app does once the script is over: the declared safe values first, then `at_end` for the rest.
    pub(crate) fn clean_up(&self, at_end: AtEnd) {
        // an arming lost by now is known before anything is written
        self.tend();
        self.after_loss();
        self.make_safe();
        if at_end == AtEnd::PutBack {
            self.put_back();
        }
        if at_end != AtEnd::Nothing {
            self.tell_unlisted();
        }
    }

    /// Gives each property the run wrote its declared safe value, the last written first, and says in the output which
    /// it could not. One that has it is neither put back nor listed as left on.
    fn make_safe(&self) {
        let safe = locked(&self.run.shown).safe.written();
        let end = self.end();
        // what the device set itself as an arming was lost stays so
        let safe: Vec<_> = safe.into_iter().filter(|safe| self.writes_at_end(&safe.path)).collect();
        for (safe, left) in safe.iter().zip((1..=safe.len()).rev()) {
            self.gives_share(end, left);
            self.show(ScriptRunStateOwned::Ending);
            match self.set_safe(safe) {
                Ok(_) => {
                    locked(&self.run.shown).left_on.forget(&safe.path);
                }
                Err(error) => {
                    self.print(&format!("`{}` could not be set to its safe value: {}", safe.path, why(error)));
                    locked(&self.unset).push(safe.path.clone());
                }
            }
        }
    }

    /// Gives the next of `left` steps its share of the time until `end`: one that never answers does not keep the others from
    /// going out.
    // spirit-level: allow(exact-units-plain-number) a divisor counted down from the length of a list, used for nothing else
    pub(crate) fn gives_share(&self, end: SessionTime, left: usize) {
        let now = self.time.now().raw();
        let left = i64::try_from(left).unwrap_or(i64::MAX).max(1);
        let share = end.raw().saturating_sub(now).max(0) / left;
        self.run.control.puts_back_until(SessionTime::new(Nanos::new(now.saturating_add(share))));
    }

    /// Writes one declared value. The gate asks nobody for one that only takes back what the run did: off, or the value
    /// from before. Any other goes out as far as the rights of the script go without a question.
    fn set_safe(&self, Safe { path, value, .. }: &Safe) -> Result<Value, HostError> {
        let is_before = |before: &Value| before.to_json() == value.to_json();
        let is_back = is_off(value) || locked(&self.run.shown).left_on.before(path).is_some_and(is_before);
        if let Some(cleans_up) = &self.cleans_up {
            cleans_up.makes_safe(path, is_back);
        }
        let answer = self.act(&Call { path: path.clone(), op: Op::Write(value.clone()) });
        if let Some(cleans_up) = &self.cleans_up {
            cleans_up.cleans_up(None);
        }
        answer
    }

    /// Writes each property the run left with another value back to its value from before, the last written first, and
    /// says in the output which it could not.
    fn put_back(&self) {
        let (away, is_cut) = {
            let shown = locked(&self.run.shown);
            (shown.left_on.away(), shown.left_on.is_cut())
        };
        if away.is_empty() && !is_cut {
            return;
        }
        // a time of its own, as short as the one of `on_end`: the script may have used that up
        self.run.control.puts_back_until(self.end());
        self.show(ScriptRunStateOwned::Ending);
        for Written { path, before, .. } in away.into_iter().filter(|written| !self.is_lost(&written.path)) {
            let done = match before {
                Ok(value) => {
                    let call = Call { path: path.clone(), op: Op::Write(value) };
                    self.act_or_take_back(&call).map(|_| ()).map_err(why)
                }
                Err(why) => Err(cut(&format!("its value before could not be read: {why}"))),
            };
            if let Err(why) = done {
                self.print(&format!("`{path}` could not be put back: {why}"));
            }
        }
        if is_cut {
            self.print("the script wrote more properties than are kept: some were not put back");
        }
    }

    /// Says in the output what is left on beside what the list has room for.
    fn tell_unlisted(&self) {
        let unlisted = locked(&self.run.shown).left_on.unlisted();
        if let Some(unlisted) = unlisted {
            self.print(&unlisted);
        }
    }

    /// When a cleanup that starts now is over.
    pub(crate) fn end(&self) -> SessionTime {
        let length = i64::from(self.limits.end_max.get()) * 1_000_000;
        SessionTime::new(Nanos::new(self.time.now().raw().saturating_add(length)))
    }

    /// Shows `state` and answers the one before.
    fn show(&self, state: ScriptRunStateOwned) -> ScriptRunStateOwned {
        let mut before = ScriptRunStateOwned::Computing;
        self.run.change(|shown| before = core::mem::replace(&mut shown.state, state));
        before
    }
}

/// The state of a run that waits for the answer of `path`.
pub(crate) fn calling(path: &str) -> ScriptRunStateOwned {
    MaxLen::new(path.to_owned()).map_or(ScriptRunStateOwned::Waiting, |path| ScriptRunStateOwned::Calling { path })
}

/// Why a write of the app after the script did not happen, in words.
fn why(error: HostError) -> String {
    match error {
        HostError::Stopped => "there was no more time".to_owned(),
        HostError::Failed(why) => cut(&why),
    }
}

/// `why`, at most [WHY_MAX] bytes of it.
fn cut(why: &str) -> String {
    why[..why.floor_char_boundary(WHY_MAX)].to_owned()
}

fn failed(error: impl fmt::Display) -> HostError {
    HostError::Failed(error.to_string())
}

impl Host for RunHost {
    fn names(&self) -> Arc<Names> {
        locked(&self.known).names.clone()
    }

    fn names_again(&self) -> Arc<Names> {
        let now = self.time.now();
        {
            let mut known = locked(&self.known);
            if known.again.is_some_and(|again| now.raw().saturating_sub(again.raw()) < TABLE_EVERY) {
                return known.names.clone();
            }
            known.again = Some(now);
        }
        // when it cannot be read the name stays unknown, and the script is told that
        if let Ok(Ok(table)) = self.wait(ScriptRunStateOwned::Waiting, self.api.table()) {
            self.knows(table);
        }
        self.names()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        self.begins()?;
        self.catches_up()?;
        if matches!(call.op, Op::Write(_)) {
            self.keep_before(&call.path)?;
        }
        self.guard(call)?;
        let answer = self.act_or_take_back(call);
        self.guarded(call, &answer);
        answer
    }

    fn open(&self, path: &str, args: &Args) -> Result<StreamId, HostError> {
        if locked(&self.streams).open.len() >= STREAMS_MAX {
            return Err(HostError::Failed(format!("a script has at most {STREAMS_MAX} streams open")));
        }
        self.catches_up()?;
        let opened = self.wait(calling(path), self.api.open(&self.table(), path, args))?;
        let items = opened.inspect_err(|error| self.notes_change(error)).map_err(failed)?;
        let mut streams = locked(&self.streams);
        streams.last += 1;
        let id = StreamId(streams.last);
        streams.open.insert(id, items);
        Ok(id)
    }

    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Next, HostError> {
        let Some(mut items) = locked(&self.streams).open.remove(&stream) else {
            return Err(HostError::Failed("the stream is closed".to_owned()));
        };
        let item = async {
            let next = async { items.next().await.map(|item| item.map_or(Next::Ended, Next::Item)) };
            match until {
                Some(until) => {
                    let late = async {
                        self.time.sleep_until(until).await;
                        Ok(Next::TimedOut)
                    };
                    futures_lite::future::or(next, late).await
                }
                None => next.await,
            }
        };
        let item = self.wait(ScriptRunStateOwned::Waiting, item);
        // the script joins what it reads: it must not look whole
        if let Some(lost) = items.take_lost() {
            self.run.print(&format!("{} bytes or items of a stream are missing here", lost.get()));
        }
        locked(&self.streams).open.insert(stream, items);
        item?.inspect_err(|error| self.notes_change(error)).map_err(failed)
    }

    fn close(&self, stream: StreamId) {
        let closed = locked(&self.streams).open.remove(&stream);
        drop(closed);
    }

    fn now(&self) -> SessionTime {
        // one that is never let go ends at its next step, whatever it reads here
        self.begins().ok();
        self.time.now()
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        self.wait(ScriptRunStateOwned::Waiting, self.time.sleep_until(at))
    }

    fn print(&self, text: &str) {
        if self.begins().is_ok() {
            self.run.print(text);
        }
    }

    fn progress(&self, progress: RunProgress) {
        if self.begins().is_ok() {
            self.run.change(|shown| shown.progress = Some(progress));
        }
    }

    fn at(&self, place: TextPlace) {
        self.run.tick(|shown| shown.at = Some(place));
    }

    fn step(&self, steps: Steps) -> Go {
        self.run.tick(|shown| shown.steps = Steps::new(shown.steps.get().saturating_add(steps.get())));
        self.hold();
        self.tend();
        self.keep_pace();
        if let Some(pace) = &self.pace {
            pace.computes(self.time.now());
        }
        if self.run.control.is_over(&*self.time) { Go::End } else { Go::On }
    }

    fn is_held(&self) -> bool {
        let is_above = |pace: &Arc<Pace>| matches!(pace.turn(self.time.now()), Turn::Hold(_));
        self.run.control.is_paused() || self.pace.as_ref().is_some_and(is_above)
    }

    fn lost(&self) {
        self.run.control.lose();
    }

    fn ending(&self) {
        // the time of its `on_end` counts from the go; without one there is nothing to clean up, and it gets none
        if self.begins().is_err() {
            return;
        }
        self.run.control.ends_at(self.end());
        self.show(ScriptRunStateOwned::Ending);
    }
}
