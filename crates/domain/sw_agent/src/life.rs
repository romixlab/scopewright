//! The programs that run in tiles: who sits where, what each does, and when one ends.

use crate::{Held, Preset, Seat, TileId, Token};
use core::any::Any;
use futures_channel::oneshot;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionId;

/// Most agents one app runs at once.
pub const AGENTS_MAX: usize = 16;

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

/// No room for one more program: [AGENTS_MAX] run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl core::fmt::Display for Full {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{AGENTS_MAX} agents run already")
    }
}

impl core::error::Error for Full {}

/// Why a line did not reach an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TellError {
    /// Its program ended, or the tile runs none.
    Ended,
    /// Its program reads nothing now, and its queue is full.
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

/// One program of the table.
struct Entry {
    seat: Seat,
    token: Token,
    phase: Phase,
    program: Option<Arc<dyn Program>>,
    /// How many tiles show it; without one it ends.
    shown: usize,
    /// Its connections; dropping them ends each.
    held: Vec<oneshot::Sender<()>>,
}

/// What a program needs of the app it runs in, which the app gives at its start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    /// The number of the app's window that takes agents; `None` while it takes none.
    pub window: Option<u8>,
    /// The file with what this PC keeps of its agents ([crate::Here]); `None` for an app that keeps nothing.
    pub kept_in: Option<PathBuf>,
}

/// The programs that run in the tiles of this app; every clone is the same table.
#[derive(Clone, Default)]
pub struct Agents {
    entries: Arc<Mutex<Vec<Entry>>>,
    host: Arc<Mutex<Host>>,
}

impl core::fmt::Debug for Agents {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Agents").field("seats", &self.seats()).finish()
    }
}

/// A tile that shows a program. Once the last one drops and none takes its place soon, the program ends.
#[derive(Debug)]
pub struct Shown {
    agents: Agents,
    tile: TileId,
}

impl Drop for Shown {
    fn drop(&mut self) {
        // TODO(AI-25): a tile rebuilt in another window shows it again within 2 s; only after that it ends.
        let gone = self.agents.at(self.tile, |entry| {
            entry.shown = entry.shown.saturating_sub(1);
            entry.shown == 0
        });
        if gone == Some(true) {
            self.agents.end(self.tile);
        }
    }
}

/// `name`, or the first of "`name` 2", "`name` 3" that no entry has.
fn free(entries: &[Entry], name: &str) -> String {
    let is_free = |name: &String| !entries.iter().any(|entry| entry.seat.name == *name);
    let numbered = (2..=AGENTS_MAX + 1).map(|number| format!("{name} {number}"));
    let mut names = core::iter::once(name.to_owned()).chain(numbered);
    names.find(is_free).unwrap_or_else(|| name.to_owned())
}

impl Agents {
    /// The table; one that panicked while it held the lock left it whole.
    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `with` on the program of `tile`.
    fn at<T>(&self, tile: TileId, with: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        self.entries().iter_mut().find(|entry| entry.seat.tile == tile).map(with)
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

    /// The first free name of `preset` among the tiles: "Claude", then "Claude 2".
    pub fn free_name(&self, preset: Preset) -> String {
        free(&self.entries(), preset.name())
    }

    /// Gives `seat` to a program about to start with `token`; the seat the tile had before ends. A name another tile
    /// runs under gets a number: the name is who its agent is ([Self::seats] tells it).
    ///
    /// # Errors
    ///
    /// [Full] when [AGENTS_MAX] run.
    pub fn sit(&self, mut seat: Seat, token: Token) -> Result<Shown, Full> {
        self.end(seat.tile);
        let tile = seat.tile;
        let mut entries = self.entries();
        if entries.len() >= AGENTS_MAX {
            return Err(Full);
        }
        seat.name = free(&entries, &seat.name);
        entries.push(Entry {
            seat,
            token,
            phase: Phase::Idle,
            program: None,
            shown: 1,
            held: Vec::new(),
        });
        drop(entries);
        Ok(Shown { agents: self.clone(), tile })
    }

    /// Keeps `program`, which started for `tile`; one whose seat is gone ends at once.
    pub fn started(&self, tile: TileId, program: Arc<dyn Program>) {
        let mut entries = self.entries();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.seat.tile == tile) {
            entry.program = Some(program);
        } else {
            drop(entries);
            program.end();
        }
    }

    /// The program of `tile` for a tile that shows it from now on; `None` when none runs.
    pub fn show(&self, tile: TileId) -> Option<(Shown, Seat, Arc<dyn Program>)> {
        let (seat, program) = self.at(tile, |entry| {
            let program = entry.program.clone()?;
            entry.shown += 1;
            Some((entry.seat.clone(), program))
        })??;
        Some((Shown { agents: self.clone(), tile }, seat, program))
    }

    /// The seat of the running program with `token`, for a connection of it; `None` for a token of none.
    pub fn hold(&self, token: &Token) -> Option<Held> {
        let mut entries = self.entries();
        let entry = entries.iter_mut().find(|entry| entry.token == *token)?;
        let (alive, ended) = oneshot::channel();
        entry.held.retain(|held| !held.is_canceled());
        entry.held.push(alive);
        Some(Held { seat: entry.seat.clone(), ended })
    }

    /// Takes the program of `tile` out: its token is refused from now on, its connections end, and it is asked to end.
    pub fn end(&self, tile: TileId) {
        let mut entries = self.entries();
        let at = entries.iter().position(|entry| entry.seat.tile == tile);
        let gone = at.map(|at| entries.remove(at));
        drop(entries); // the program ends outside the lock
        if let Some(program) = gone.and_then(|entry| entry.program) {
            program.end();
        }
    }

    /// Ends every program of the project of `session`, which closes.
    pub fn end_session(&self, session: SessionId) {
        for seat in self.seats().into_iter().filter(|seat| seat.session == session) {
            self.end(seat.tile);
        }
    }

    /// Puts `line` at the prompt of the agent in `tile`, without Enter.
    ///
    /// # Errors
    ///
    /// [TellError] when none runs there.
    pub fn tell(&self, tile: TileId, line: &str) -> Result<(), TellError> {
        let program = self.at(tile, |entry| entry.program.clone()).flatten().ok_or(TellError::Ended)?;
        program.paste(line)
    }

    /// Notes what the agent in `tile` does.
    pub fn set_phase(&self, tile: TileId, phase: Phase) {
        self.at(tile, |entry| entry.phase = phase);
    }

    /// What the agent in `tile` does; `None` when none runs there.
    pub fn phase(&self, tile: TileId) -> Option<Phase> {
        self.at(tile, |entry| entry.phase)
    }

    /// Who runs, in the order they started.
    pub fn seats(&self) -> Vec<Seat> {
        self.entries().iter().map(|entry| entry.seat.clone()).collect()
    }

    /// The agents that work or wait in the project of `session`, or in all of them: closing it asks once about them all.
    pub fn working(&self, session: Option<SessionId>) -> Vec<Working> {
        let entries = self.entries();
        let busy = entries.iter().filter(|entry| matches!(entry.phase, Phase::Working | Phase::Waiting));
        let here = busy.filter(|entry| session.is_none_or(|session| entry.seat.session == session));
        here.map(|entry| Working { seat: entry.seat.clone(), phase: entry.phase }).collect()
    }
}
