//! The programs that run in tiles: who sits where, what each does, and when one ends.

pub(crate) mod door;
pub(crate) mod link;

use crate::token::kept_name;
use crate::{Preset, Seat, TileId, Token};
use core::any::Any;
#[cfg(not(target_arch = "wasm32"))]
use core::time::Duration;
use link::Links;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
use sw_api_types::SessionId;
use ww_si::Millis;

/// Most agents one app runs at once.
pub const AGENTS_MAX: usize = 16;

/// How long a program without a tile goes on: a tile rebuilt on another page, in another layout or window shows it again
/// within it.
const REBUILD_MAX: Millis<u32> = Millis::new(2_000);

/// What an agent does, as its tile's title tells it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// Nothing is known, or it waits for the person's next prompt.
    #[default]
    Idle,
    /// It works.
    Working,
    /// It waits for the person: a question of its own, or a call the policy asks about.
    Waiting,
    /// It ended its turn since the person last looked.
    Done,
}

/// A program running in a tile, as the tile's crate starts it: the text and the process.
///
/// Dropping the last handle ends the program.
pub trait Program: Any + Send + Sync {
    /// Asks it to end, and makes it end when it does not. Returns at once.
    fn end(&self);

    /// Puts `line` at the agent's prompt as a paste, without Enter.
    ///
    /// # Errors
    ///
    /// [TellError] when the program takes nothing any more, or nothing now.
    fn paste(&self, line: &str) -> Result<(), TellError>;
}

/// Why a tile gets no seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SitError {
    /// No room for one more program: [AGENTS_MAX] run.
    Full,
    /// The app quits: nobody would end the program ([Agents::end_all]).
    Quits,
    /// A tile of another project with the same number runs a program, which goes on: this one is a copy of that tile.
    Elsewhere,
}

impl core::fmt::Display for SitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Full => write!(f, "{AGENTS_MAX} agents run already"),
            Self::Quits => f.write_str("the app quits"),
            Self::Elsewhere => f.write_str("the tile this one was copied from runs a program in another project"),
        }
    }
}

impl core::error::Error for SitError {}

/// Why a line did not reach an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TellError {
    /// Its program ended, or the tile runs none.
    Ended,
    /// Its program reads nothing now: its queue is full, or it does not ask for pastes in brackets.
    Busy,
}

impl core::fmt::Display for TellError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Ended => "the agent has ended",
            Self::Busy => "the agent takes no input now",
        })
    }
}

impl core::error::Error for TellError {}

/// A program that would end with what the person closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Working {
    /// Who runs.
    pub seat: Seat,
    /// What it does.
    pub phase: Phase,
}

/// The calls an agent made to the app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Calls {
    /// How many it began since its program started.
    pub begun: u64,
    /// How many of them run or wait now.
    pub open: usize,
}

/// A call of a tile's agent on its way; dropped once it ended, however it did.
#[derive(Debug)]
pub struct Calling {
    /// Weak: a call keeps no program of an app that is gone.
    table: Weak<Mutex<Table>>,
    /// The program that calls; `None` once it was gone as the call began.
    number: Option<Number>,
}

impl Drop for Calling {
    fn drop(&mut self) {
        if let Some((table, number)) = self.table.upgrade().zip(self.number)
            && let Some(entry) = locked(&table).numbered(number)
        {
            entry.calls.open = entry.calls.open.saturating_sub(1);
        }
    }
}

/// Tells the programs of a table apart, also those that ran one after the other in the same tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Number(u64);

/// One program of the table.
struct Entry {
    number: Number,
    seat: Seat,
    token: Token,
    phase: Phase,
    calls: Calls,
    program: Option<Arc<dyn Program>>,
    /// How many tiles show it; without one it ends.
    shown: usize,
    /// How often the last tile that showed it went: a wait begun at an earlier time ends nothing.
    left: u64,
    /// [Entry::left] as the app last heard that no tile shows it ([Agents::take_lost]).
    told: u64,
    /// It ended by itself: the table only keeps its text for the tile.
    is_over: bool,
    /// Closes once nothing of it runs any more ([Agents::on_end]).
    over: Option<Receiver<()>>,
    /// Its connections; dropping them ends each.
    links: Links,
}

/// The programs, in the order they started.
#[derive(Default)]
struct Table {
    entries: Vec<Entry>,
    /// Of each program taken out while it still ran: a quit waits for them too.
    ending: Vec<Receiver<()>>,
    /// The programs started so far.
    started: u64,
    /// The app quits: no program gets a seat any more.
    is_quitting: bool,
}

impl core::fmt::Debug for Table {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Table").field("started", &self.started).finish_non_exhaustive()
    }
}

impl Table {
    /// The program `number`.
    fn numbered(&mut self, number: Number) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.number == number)
    }

    /// Takes out the first program that `is_it`, and notes that it may still run.
    fn take(&mut self, is_it: impl FnMut(&Entry) -> bool) -> Option<Entry> {
        let at = self.entries.iter().position(is_it)?;
        let mut gone = self.entries.remove(at);
        if let Some(over) = gone.over.take() {
            self.ends(over);
        }
        Some(gone)
    }

    /// Notes a program without a seat that runs until `over` closes, and forgets those that are over.
    fn ends(&mut self, over: Receiver<()>) {
        self.ending.retain(|over| over.try_recv() == Err(TryRecvError::Empty));
        self.ending.push(over);
    }
}

/// The table under its lock; one that panicked while it held the lock left it whole.
fn locked(table: &Mutex<Table>) -> MutexGuard<'_, Table> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Holds what it is given for the time given, then drops it, without making the caller wait.
type Timer = Arc<dyn Fn(Millis<u32>, Box<dyn Send>) + Send + Sync>;

/// The timer of an app: a thread that sleeps.
#[cfg(not(target_arch = "wasm32"))]
fn sleep(wait: Millis<u32>, held: Box<dyn Send>) {
    let sleeps = move || {
        std::thread::sleep(wait.into());
        drop(held);
    };
    // Without a thread `held` drops here: the program ends at once instead of never.
    let _thread = std::thread::Builder::new().name("sw-agent-left".to_owned()).spawn(sleeps);
}

/// A browser runs no program that could wait.
#[cfg(target_arch = "wasm32")]
fn sleep(_wait: Millis<u32>, held: Box<dyn Send>) {
    drop(held);
}

/// A program no tile shows. Dropped, it ends the program unless a tile showed it since.
struct Left {
    /// Weak: a wait keeps no program of an app that is gone.
    table: Weak<Mutex<Table>>,
    number: Number,
    /// [Entry::left] as the wait began.
    left: u64,
}

impl Drop for Left {
    fn drop(&mut self) {
        let Some(table) = self.table.upgrade() else { return };
        let is_left = |entry: &Entry| entry.number == self.number && entry.shown == 0 && entry.left == self.left;
        let gone = locked(&table).take(is_left);
        end(gone);
    }
}

/// Asks the program of `gone` to end and drops its connections. Call it without the table's lock.
fn end(gone: Option<Entry>) {
    if let Some(program) = gone.and_then(|entry| entry.program) {
        program.end();
    }
}

/// The programs asked to end with the app, while they do ([Agents::end_all]).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct Ends {
    over: Vec<Receiver<()>>,
    asked: Instant,
}

#[cfg(not(target_arch = "wasm32"))]
impl Ends {
    /// Waits until every program is over, at most until `wait_max` after they were asked; whether all are. One whose
    /// thread never said it would tell ([Agents::on_end]) is not waited for.
    // spirit-level: allow(exact-units-plain-number) set beside the time a pseudo terminal gives, and handed to a channel: both take std's
    pub fn wait(self, wait_max: Duration) -> bool {
        self.over.iter().fold(true, |all, over| {
            let left = wait_max.saturating_sub(self.asked.elapsed());
            // nothing is ever sent: the channel closes with the program
            all & (over.recv_timeout(left) == Err(mpsc::RecvTimeoutError::Disconnected))
        })
    }
}

/// What a program needs of the app it runs in, which the app gives at its start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    /// The number of the app's window that takes agents; `None` while it takes none.
    pub window: Option<u8>,
    /// The file with what this PC keeps of its agents ([crate::Here]); `None` for an app that keeps nothing.
    pub kept_in: Option<PathBuf>,
    /// The folder this app keeps projects in, where a program of a project without a file starts; `None` for an app that
    /// keeps none.
    pub projects: Option<PathBuf>,
    /// The app's own program, as the app started: once an update replaced the file, the system names one that is gone.
    pub app: Option<PathBuf>,
    /// Whether a new conversation of Claude or Codex starts with a short prompt (AI-30).
    pub greets: bool,
}

/// The programs that run in the tiles of this app; every clone is the same table.
#[derive(Clone)]
pub struct Agents {
    table: Arc<Mutex<Table>>,
    host: Arc<Mutex<Host>>,
    door: door::Way,
    timer: Timer,
}

impl Default for Agents {
    fn default() -> Self {
        Self::with_timer(sleep)
    }
}

impl core::fmt::Debug for Agents {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Agents").field("seats", &self.seats()).finish()
    }
}

/// A tile that shows a program. Once the last one drops and none takes its place within 2 s, the program ends.
#[derive(Debug)]
pub struct Shown {
    agents: Agents,
    number: Number,
}

impl Drop for Shown {
    fn drop(&mut self) {
        let last = locked(&self.agents.table).numbered(self.number).and_then(|entry| {
            entry.shown = entry.shown.saturating_sub(1);
            (entry.shown == 0).then(|| {
                entry.left += 1;
                entry.left
            })
        });
        if let Some(left) = last {
            let table = Arc::downgrade(&self.agents.table);
            (self.agents.timer)(REBUILD_MAX, Box::new(Left { table, number: self.number, left }));
        }
    }
}

/// `name` of an agent on the PC `host`, or the first of "`name` 2", "`name` 3" that no entry has, also as a project
/// keeps it.
fn free(entries: &[Entry], name: &str, host: Option<&str>) -> String {
    let is_free = |name: &String| {
        let kept = kept_name(name, host);
        !entries.iter().any(|entry| entry.seat.kept_name() == kept)
    };
    // one more than there are entries: one of them is free
    let numbered = (2..=entries.len() + 1).map(|number| format!("{name} {number}"));
    let mut names = core::iter::once(name.to_owned()).chain(numbered);
    names.find(is_free).unwrap_or_else(|| name.to_owned())
}

impl Agents {
    /// An empty table that waits for a tile to be rebuilt with `timer`: it holds what it is given for the time given,
    /// then drops it.
    pub fn with_timer(timer: impl Fn(Millis<u32>, Box<dyn Send>) + Send + Sync + 'static) -> Self {
        let host = Host { app: std::env::current_exe().ok(), ..Host::default() };
        Self {
            table: Arc::default(),
            host: Arc::new(Mutex::new(host)),
            door: door::Way::default(),
            timer: Arc::new(timer),
        }
    }

    /// Runs `with` on the program of `tile`.
    fn at<T>(&self, tile: TileId, with: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        locked(&self.table).entries.iter_mut().find(|entry| entry.seat.tile == tile).map(with)
    }

    /// Runs `with` on the program of `tile` while it is not over.
    fn running<T>(&self, tile: TileId, with: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        self.at(tile, |entry| (!entry.is_over).then(|| with(entry))).flatten()
    }

    /// The app these programs run in.
    pub fn host(&self) -> Host {
        self.host.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Notes the number of the app's window that takes agents, `None` while none does.
    pub fn set_window(&self, window: Option<u8>) {
        self.host.lock().unwrap_or_else(PoisonError::into_inner).window = window;
    }

    /// Notes the file this PC keeps the tiles' last starts in.
    pub fn keep_in(&self, file: PathBuf) {
        self.host.lock().unwrap_or_else(PoisonError::into_inner).kept_in = Some(file);
    }

    /// Notes the folder this app keeps projects in.
    pub fn keep_projects_in(&self, folder: PathBuf) {
        self.host.lock().unwrap_or_else(PoisonError::into_inner).projects = Some(folder);
    }

    /// Notes whether a new conversation starts with a short prompt.
    pub fn set_greets(&self, greets: bool) {
        self.host.lock().unwrap_or_else(PoisonError::into_inner).greets = greets;
    }

    /// The first free name of `preset` among the tiles: "Claude", then "Claude 2".
    pub fn free_name(&self, preset: Preset) -> String {
        free(&locked(&self.table).entries, preset.name(), None)
    }

    /// Gives `seat` to a program about to start with `token`; the seat the tile had before ends, unless this one is
    /// refused. A name another tile runs under gets a number: the name is who its agent is ([Self::seats] tells it).
    ///
    /// # Errors
    ///
    /// [SitError] when [AGENTS_MAX] run in other tiles, the app quits, or the tile has a program in another project.
    pub fn sit(&self, mut seat: Seat, token: Token) -> Result<Shown, SitError> {
        let mut table = locked(&self.table);
        if table.is_quitting {
            return Err(SitError::Quits);
        }
        let is_elsewhere = |entry: &Entry| entry.seat.tile == seat.tile && entry.seat.session != seat.session;
        if table.entries.iter().any(is_elsewhere) {
            return Err(SitError::Elsewhere);
        }
        let others = table.entries.iter().filter(|entry| !entry.is_over && entry.seat.tile != seat.tile);
        if others.count() >= AGENTS_MAX {
            return Err(SitError::Full);
        }
        let before = table.take(|entry| entry.seat.tile == seat.tile);
        seat.name = free(&table.entries, &seat.name, seat.host.as_deref());
        table.started += 1;
        let number = Number(table.started);
        table.entries.push(Entry {
            number,
            seat,
            token,
            phase: Phase::Idle,
            calls: Calls::default(),
            program: None,
            shown: 1,
            left: 0,
            told: 0,
            is_over: false,
            over: None,
            links: Links::default(),
        });
        drop(table);
        end(before); // outside the lock
        Ok(Shown { agents: self.clone(), number })
    }

    /// Keeps `program`, which started for `tile`; one whose seat is gone ends at once.
    pub fn started(&self, tile: TileId, program: Arc<dyn Program>) {
        let kept = self.at(tile, |entry| entry.program = Some(Arc::clone(&program)));
        if kept.is_none() {
            program.end();
        }
    }

    /// What the thread of the program with `token` calls once the program ended by itself: the token is refused from then
    /// on, its connections end, and it neither works nor waits. Its tile keeps the text. Take it before the program
    /// starts, and drop it once nothing the program started runs any more: [Self::end_all] waits for that, not for the
    /// call.
    pub fn on_end(&self, token: &Token) -> impl FnMut() + Send + 'static + use<> {
        let (alive, over) = mpsc::sync_channel::<()>(0);
        let mut table = locked(&self.table);
        let mut number = None;
        if let Some(entry) = table.entries.iter_mut().find(|entry| entry.token == *token) {
            entry.over = Some(over);
            number = Some(entry.number);
        } else {
            table.ends(over); // its project closed meanwhile: it starts and ends at once
        }
        drop(table);
        // weak: the program's thread holds this, and the table holds the program
        let table = Arc::downgrade(&self.table);
        move || {
            let _until_dropped = &alive;
            if let Some((table, number)) = table.upgrade().zip(number.take()) {
                let held = locked(&table).numbered(number).map(|entry| {
                    entry.is_over = true;
                    entry.phase = Phase::Idle;
                    entry.links.close()
                });
                drop(held); // the connections wake outside the lock
            }
        }
    }

    /// The session whose project `tile` has a program in, also one that is over; `None` when the tile has none.
    pub fn session_of(&self, tile: TileId) -> Option<SessionId> {
        self.at(tile, |entry| entry.seat.session)
    }

    /// The program of `tile` in the project of `session`, for a tile that shows it from now on, also one that is over and
    /// left its text; `None` when the tile has none there. A layout or a copy of a project brings the number of a tile to
    /// another project, whose tile gets nothing of this one.
    pub fn show(&self, tile: TileId, session: SessionId) -> Option<(Shown, Seat, Arc<dyn Program>)> {
        self.show_if(tile, |entry| entry.seat.session == session)
    }

    /// Whether one tile alone shows the program of `tile`.
    pub fn is_shown_once(&self, tile: TileId) -> bool {
        self.at(tile, |entry| entry.shown == 1).unwrap_or_default()
    }

    /// As [Self::show], for a tile built anew that does not know its project yet: the program only while no other tile
    /// shows it, as after the tile it was built from is gone.
    pub fn show_left(&self, tile: TileId) -> Option<(Shown, Seat, Arc<dyn Program>)> {
        self.show_if(tile, |entry| entry.shown == 0)
    }

    /// The program of `tile` when `is_its`, for a tile that shows it from now on.
    fn show_if(&self, tile: TileId, is_its: impl FnOnce(&Entry) -> bool) -> Option<(Shown, Seat, Arc<dyn Program>)> {
        let (number, seat, program) = self.at(tile, |entry| {
            let program = entry.program.clone().filter(|_| is_its(entry))?;
            entry.shown += 1;
            Some((entry.number, entry.seat.clone(), program))
        })??;
        Some((Shown { agents: self.clone(), number }, seat, program))
    }

    /// Takes the program of `tile` out: its token is refused from now on, its connections end, and it is asked to end.
    pub fn end(&self, tile: TileId) {
        let gone = locked(&self.table).take(|entry| entry.seat.tile == tile);
        end(gone); // outside the lock
    }

    /// Ends every program of the project of `session`, which closes.
    pub fn end_session(&self, session: SessionId) {
        loop {
            let gone = locked(&self.table).take(|entry| entry.seat.session == session);
            if gone.is_none() {
                return;
            }
            end(gone);
        }
    }

    /// Asks every program to end, as the app does, and lets no other start; [Ends::wait] waits for them and for those
    /// asked before that still run.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn end_all(&self) -> Ends {
        let mut table = locked(&self.table);
        table.is_quitting = true;
        let gone: Vec<Entry> = core::iter::from_fn(|| table.take(|_| true)).collect();
        let over = core::mem::take(&mut table.ending);
        drop(table);
        let asked = Instant::now();
        gone.into_iter().for_each(|entry| end(Some(entry)));
        Ends { over, asked }
    }

    /// Puts `line` at the prompt of the agent in `tile`, without Enter.
    ///
    /// # Errors
    ///
    /// [TellError] when none runs there.
    pub fn tell(&self, tile: TileId, line: &str) -> Result<(), TellError> {
        let program = self.running(tile, |entry| entry.program.clone()).flatten().ok_or(TellError::Ended)?;
        program.paste(line)
    }

    /// Notes what the agent in `tile` does.
    pub fn set_phase(&self, tile: TileId, phase: Phase) {
        self.running(tile, |entry| entry.phase = phase);
    }

    /// What the agent in `tile` does; `None` when none runs there.
    pub fn phase(&self, tile: TileId) -> Option<Phase> {
        self.running(tile, |entry| entry.phase)
    }

    /// Notes that the agent in `tile` calls the app, until what this returns is dropped.
    pub fn call(&self, tile: TileId) -> Calling {
        let number = self.running(tile, |entry| {
            entry.calls.begun += 1;
            entry.calls.open += 1;
            entry.number
        });
        Calling { table: Arc::downgrade(&self.table), number }
    }

    /// The calls the agent in `tile` made; none when none runs there.
    pub fn calls(&self, tile: TileId) -> Calls {
        self.running(tile, |entry| entry.calls).unwrap_or_default()
    }

    /// Who runs, in the order they started.
    pub fn seats(&self) -> Vec<Seat> {
        let table = locked(&self.table);
        let running = table.entries.iter().filter(|entry| !entry.is_over);
        running.map(|entry| entry.seat.clone()).collect()
    }

    /// The agents that work or wait in the project of `session`, or in all of them: closing it asks once about them all.
    pub fn working(&self, session: Option<SessionId>) -> Vec<Working> {
        let table = locked(&self.table);
        let busy = table.entries.iter().filter(|entry| matches!(entry.phase, Phase::Working | Phase::Waiting));
        let here = busy.filter(|entry| session.is_none_or(|session| entry.seat.session == session));
        here.map(|entry| Working { seat: entry.seat.clone(), phase: entry.phase }).collect()
    }

    /// The agents that work or wait and lost their last tile, each once per loss: the app shows them again before their
    /// 2 s end, as a tile's own close asks about them first.
    pub fn take_lost(&self) -> Vec<Working> {
        let mut table = locked(&self.table);
        let busy = table.entries.iter_mut().filter(|entry| matches!(entry.phase, Phase::Working | Phase::Waiting));
        let lost = busy.filter(|entry| entry.shown == 0 && entry.program.is_some());
        lost.filter_map(|entry| {
            let told = core::mem::replace(&mut entry.told, entry.left);
            (told != entry.left).then(|| Working { seat: entry.seat.clone(), phase: entry.phase })
        })
        .collect()
    }
}
