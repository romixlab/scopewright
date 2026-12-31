//! The thread of a lane's filter: it judges the runs of the lane, sleeps until the store tells of more, and goes on.

use crate::fields::{Of, Rule, has_same_paths};
use crate::judge::piece;
use crate::open::Open;
use crate::results::{Numbers, RunResult, of_runs, step};
use crate::todo::Judged;
use crate::{Again, Fields, LaneState, Source};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, Subscription};
use sw_capture::{Tick, TickSpan};
use sw_capture_api::TrackKind;
use sw_looks::Wakes;
use sw_reader::Ordinals;
use sw_session_host::lock::locked;
use sw_track_reads::{Opened, Placed};
use ww_si::Millis;

/// Most items of one piece: a stop and a new look at what the window shows wait for one.
const PIECE_MAX: u64 = 4096;
/// Shortest time between two results of one lane, and between two looks at a store that grows.
const REST: Millis<u32> = Millis::new(50);
/// Most runs of one lane judged.
const RUNS_MAX: usize = 4096;

/// The filter of a lane at work. Its thread ends once this is dropped.
pub(crate) struct Worker {
    shared: Arc<Shared>,
}

struct Shared {
    text: Arc<str>,
    asked: Mutex<Asked>,
    /// Told of each change of what is asked.
    moved: Condvar,
    state: Mutex<LaneState>,
}

/// What the thread is asked.
#[derive(Default)]
struct Asked {
    is_stopped: bool,
    /// The store has more, or the rest below changed.
    is_news: bool,
    /// What the window shows; `None` before a window told.
    first: Option<Range<Tick>>,
    /// The items to judge again.
    again: Vec<(RunId, Again)>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.ask(|asked| asked.is_stopped = true);
    }
}

impl Worker {
    pub(crate) fn start(track: TrackId, text: &str, source: Arc<dyn Source>, wakes: Arc<Wakes>) -> Self {
        let text: Arc<str> = text.into();
        let state = LaneState {
            text: Arc::clone(&text),
            result: None,
            is_slow: false,
            fault: None,
        };
        let shared = Arc::new(Shared {
            text,
            asked: Mutex::default(),
            moved: Condvar::new(),
            state: Mutex::new(state),
        });
        let mut work = Work {
            shared: Arc::clone(&shared),
            track,
            source,
            wakes,
            news: None,
            runs: Vec::new(),
            told: None,
        };
        let thread = std::thread::Builder::new().name("lane-filter".to_owned());
        if let Err(error) = thread.spawn(move || work.serve()) {
            locked(&shared.state).fault = Some(format!("the filter did not start: {error}").into());
        }
        Self { shared }
    }

    pub(crate) fn text(&self) -> &str {
        &self.shared.text
    }

    pub(crate) fn state(&self) -> LaneState {
        locked(&self.shared.state).clone()
    }

    pub(crate) fn look_first(&self, range: Range<Tick>) {
        // a window tells it with every frame
        if locked(&self.shared.asked).first.as_ref() != Some(&range) {
            self.shared.ask(|asked| asked.first = Some(range));
        }
    }

    pub(crate) fn look_again(&self) {
        self.shared.ask(|_| {});
    }

    pub(crate) fn judge_again(&self, run: RunId, again: Again) {
        self.shared.ask(|asked| {
            // one more of the same, as a window that draws twice asks it, is one
            let again = (run, again);
            if !asked.again.contains(&again) {
                asked.again.push(again);
            }
        });
    }
}

impl Shared {
    fn ask(&self, change: impl FnOnce(&mut Asked)) {
        let mut asked = locked(&self.asked);
        change(&mut asked);
        asked.is_news = true;
        drop(asked);
        self.moved.notify_all();
    }

    fn is_stopped(&self) -> bool {
        locked(&self.asked).is_stopped
    }

    /// Waits until something was asked; `false` once the filter is over.
    fn wait(&self) -> bool {
        let asked = locked(&self.asked);
        let rest = Duration::from_millis(REST.get().into());
        let (asked, _) = self
            .moved
            .wait_timeout_while(asked, rest, |asked| !asked.is_stopped)
            .expect("nothing panics while it holds what is asked");
        let asked = self
            .moved
            .wait_while(asked, |asked| !asked.is_stopped && !asked.is_news)
            .expect("nothing panics while it holds what is asked");
        !asked.is_stopped
    }
}

/// What the thread holds.
struct Work {
    shared: Arc<Shared>,
    track: TrackId,
    source: Arc<dyn Source>,
    wakes: Arc<Wakes>,
    /// The changes of the store, and which store that is.
    news: Option<(Weak<Store>, Subscription)>,
    runs: Vec<Run>,
    /// When the last result was told.
    told: Option<Instant>,
}

/// A run of the lane as far as it is judged.
struct Run {
    id: RunId,
    fields: Fields,
    rule: Rule,
    result: RunResult,
    judged: Judged,
    is_state: bool,
    /// The judged items whose numbers are not final.
    open: Open,
    /// Whether nothing of it is left now.
    is_done: bool,
    /// Whether nothing of it is left ever: it is closed, and judged to its end.
    is_over: bool,
}

/// How a pass over the runs ended.
#[derive(Debug, PartialEq, Eq)]
enum Pass {
    /// All there is was judged.
    Done,
    /// Something was asked meanwhile: another pass begins at once.
    Again,
}

/// Which items a turn over the runs judges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Shown,
    All,
}

/// What a pass knows of a run.
struct Look<'l> {
    turn: Turn,
    numbers: Ordinals,
    /// The items the window shows, by their numbers.
    shown: Option<&'l Range<u64>>,
    /// The time the window shows, on the clock of the track.
    span: Option<TickSpan>,
}

impl Work {
    fn serve(&mut self) {
        loop {
            let Some(store) = self.source.store() else { return };
            self.listen(&store);
            let passed = self.pass(&store);
            // a closed project does not wait for this thread
            drop(store);
            match passed {
                Ok(Pass::Again) if !self.shared.is_stopped() => continue,
                Ok(_) => {}
                Err(why) => self.fail(&why),
            }
            if !self.shared.wait() {
                return;
            }
        }
    }

    /// Has the changes of `store` wake the thread from here on.
    fn listen(&mut self, store: &Arc<Store>) {
        let of = Arc::downgrade(store);
        locked(&self.shared.asked).is_news = false;
        if let Some((_, news)) = self.news.as_mut().filter(|(known, _)| known.ptr_eq(&of)) {
            news.take();
            return;
        }
        let news = store.subscribe();
        let shared = Arc::downgrade(&self.shared);
        news.on_change(move || {
            if let Some(shared) = shared.upgrade() {
                shared.ask(|_| {});
            }
        });
        self.news = Some((of, news));
        self.runs.clear();
    }

    /// Judges what is there and not judged yet: what the window shows, then the rest.
    fn pass(&mut self, store: &Arc<Store>) -> Result<Pass, String> {
        let mut ids = self.source.runs(self.track);
        ids.truncate(RUNS_MAX);
        if ids.is_empty() {
            return Err(crate::NotFilterable::NoRun.to_string());
        }
        self.runs.retain(|run| ids.contains(&run.id));
        let (first, again) = {
            let mut asked = locked(&self.shared.asked);
            (asked.first.clone(), std::mem::take(&mut asked.again))
        };
        for (id, again) in again {
            if let Some(run) = self.runs.iter_mut().find(|run| run.id == id) {
                run.forget(&again);
            }
        }
        self.drop_renamed()?;
        for run in &mut self.runs {
            run.is_done = run.is_over;
        }
        for turn in [Turn::Shown, Turn::All] {
            for id in &ids {
                if self.run((store, *id), turn, first.as_ref())? == Pass::Again {
                    return Ok(Pass::Again);
                }
            }
        }
        self.tell()?;
        Ok(Pass::Done)
    }

    /// Drops the runs of CAN frames whose signals another DBC file names since: they are judged from the start again.
    fn drop_renamed(&mut self) -> Result<(), String> {
        let mut renamed = Vec::new();
        for run in &self.runs {
            let Of::Can(had) = &run.fields.of else { continue };
            let is_same = match (had, self.source.database(TrackRef { run: run.id, track: self.track })?) {
                (Some(had), Some(now)) => Arc::ptr_eq(had, &now),
                (None, None) => true,
                _ => false,
            };
            if !is_same {
                renamed.push(run.id);
            }
        }
        self.runs.retain(|run| !renamed.contains(&run.id));
        Ok(())
    }

    /// Judges the items of the run `id` that `turn` names.
    fn run(&mut self, (store, id): (&Arc<Store>, RunId), turn: Turn, first: Option<&Range<Tick>>) -> Result<Pass, String> {
        if self.runs.iter().any(|run| run.id == id && run.is_over) {
            return Ok(Pass::Done);
        }
        let track = TrackRef { run: id, track: self.track };
        let placed: Placed = self.source.open(track)?;
        let opened = Opened::new(&placed).map_err(|error| error.to_string())?;
        let at = match self.runs.iter().position(|run| run.id == id) {
            Some(at) => at,
            None => {
                let run = self.begin(store, track, &opened)?;
                self.runs.push(run);
                self.runs.len() - 1
            }
        };
        let numbers = opened.reader.numbers().unwrap_or_default();
        let shown = first.map(|range| opened.reader.ordinals(range)).transpose().map_err(|error| error.to_string())?;
        let own = |at: Tick| Tick(at.0.saturating_sub(placed.shift.0));
        let span = first.and_then(|range| TickSpan::new(own(range.start), own(range.end)));
        let look = Look { turn, numbers, shown: shown.as_ref(), span };
        if let Some(run) = self.runs.get_mut(at) {
            run.keep_numbers(&opened, numbers)?;
        }
        loop {
            let Some(run) = self.runs.get_mut(at) else { return Ok(Pass::Done) };
            if !run.go_on((store, track, &opened), &look)? {
                run.is_done = turn == Turn::All;
                run.is_over = run.is_done && !opened.info.open;
                return Ok(Pass::Done);
            }
            self.tell_sometimes()?;
            let asked = locked(&self.shared.asked);
            if asked.is_stopped || !asked.again.is_empty() || asked.first.as_ref() != first {
                return Ok(Pass::Again);
            }
        }
    }

    /// Begins to judge the run of `track`.
    fn begin(&self, store: &Arc<Store>, track: TrackRef, opened: &Opened<'_>) -> Result<Run, String> {
        let database = if Fields::has_database(opened) {
            self.source.database(track)?
        } else {
            None
        };
        let fields = Fields::of(opened, database).map_err(|error| error.to_string())?.map_err(|why| why.to_string())?;
        let rule = fields
            .kept(&self.shared.text, self.source.language().as_deref())
            .map_err(|error| error.to_string())?;
        let is_state = opened.info.kind == TrackKind::State;
        let result = range_result(store, track, (&fields, &rule)).unwrap_or_else(RunResult::own);
        let judged = Judged::default();
        Ok(Run {
            id: track.run,
            fields,
            rule,
            result,
            judged,
            is_state,
            open: Open::default(),
            is_done: false,
            is_over: false,
        })
    }

    /// Tells the result so far, but no more often than [REST].
    fn tell_sometimes(&mut self) -> Result<(), String> {
        let rest = Duration::from_millis(REST.get().into());
        if self.told.is_none_or(|told| told.elapsed() >= rest) {
            self.tell()?;
        }
        Ok(())
    }

    fn tell(&mut self) -> Result<(), String> {
        self.told = Some(Instant::now());
        let is_final = self.runs.iter().all(|run| run.is_done);
        let is_slow = self.runs.iter().any(|run| run.rule.is_slow());
        let runs = self.runs.iter().map(|run| (run.id, run.result.snapshot())).collect();
        let result = of_runs(runs, is_final)?;
        {
            let mut state = locked(&self.shared.state);
            state.result = Some(result);
            state.is_slow = is_slow;
            state.fault = None;
        }
        self.wakes.wake();
        Ok(())
    }

    fn fail(&self, why: &str) {
        locked(&self.shared.state).fault = Some(why.into());
        self.wakes.wake();
    }
}

/// The judge of eventfull, where `rule` is a range of one number that it reads by the same path.
fn range_result(store: &Store, track: TrackRef, (fields, rule): (&Fields, &Rule)) -> Option<RunResult> {
    let Rule::Items(filter) = rule else { return None };
    let range = filter.range().filter(|range| has_same_paths(fields, range.name))?;
    RunResult::range(store, (track.run, track.track), &range)
}

impl Run {
    fn forget(&mut self, again: &Again) {
        self.is_over = false;
        if matches!(self.result, RunResult::Range(_)) {
            // eventfull's judge finds by itself what moved, but keeps the rest: a changed item has the rule judge the run from the start
            if matches!(again, Again::Items(_)) {
                self.result = RunResult::own();
                self.judged = Judged::default();
            }
            return;
        }
        match again {
            Again::Items(ordinals) => self.judged.forget(ordinals),
            Again::Open => self.forget_from(self.open.first().unwrap_or_default()),
        }
    }

    fn forget_from(&mut self, ordinal: u64) {
        self.judged.forget(&(ordinal..u64::MAX));
        self.open.forget_from(ordinal);
    }

    /// Forgets the items judged whose numbers others have since: one came out of order, or a state was put before them.
    fn keep_numbers(&mut self, opened: &Opened<'_>, numbers: Ordinals) -> Result<(), String> {
        let read = |ordinals| opened.reader.numbered(ordinals);
        self.open.settle(numbers.first);
        // states are never final while they are written, and may be many: the last one tells of all
        let is_same = self.is_state && self.open.is_last_there(read).map_err(|error| error.to_string())?;
        if !is_same && let Some(from) = self.open.moved(read).map_err(|error| error.to_string())? {
            self.forget_from(from);
        }
        self.open.settle(numbers.stable);
        Ok(())
    }

    /// Judges the next piece that `look` asks for; `false` once there is none.
    fn go_on(&mut self, (store, track, opened): (&Store, TrackRef, &Opened<'_>), look: &Look<'_>) -> Result<bool, String> {
        let Look { turn, numbers, shown, span } = *look;
        if let RunResult::Range(judge) = &mut self.result {
            // it takes the shown part first by itself
            return Ok(turn == Turn::All && step(judge, store, span)?);
        }
        let all = numbers.first..numbers.end.max(numbers.first);
        let next = match (turn, shown) {
            (Turn::Shown, None) => None,
            (Turn::Shown, Some(shown)) => self.judged.missing(&(shown.start.max(all.start)..shown.end.min(all.end)), PIECE_MAX),
            (Turn::All, _) => self.judged.next(&all, shown, PIECE_MAX),
        };
        let Some(mut next) = next else { return Ok(false) };
        let is_open = next.start >= numbers.stable;
        if !is_open {
            // a piece holds items of one kind
            next.end = next.end.min(numbers.stable);
        }
        let kind = match (self.is_state, is_open) {
            (true, _) => Numbers::States,
            (false, true) => Numbers::Open,
            (false, false) => Numbers::Final,
        };
        let judged = piece((store, track, opened), (&self.fields.of, &self.rule), (next.clone(), kind))?;
        if is_open {
            self.open.add(judged.seen.iter().copied());
        }
        self.result.add((next.clone(), kind), judged)?;
        self.judged.add(next);
        Ok(true)
    }
}
