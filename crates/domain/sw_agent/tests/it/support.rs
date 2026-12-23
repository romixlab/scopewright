//! A program that runs nothing: it counts what it is asked.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_agent::{Agents, Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api_types::SessionId;

/// A pretend program.
#[derive(Default)]
pub(crate) struct Counted {
    ends: AtomicUsize,
    lines: Mutex<Vec<String>>,
}

impl Counted {
    /// How often it was asked to end.
    pub(crate) fn ends(&self) -> usize {
        self.ends.load(Ordering::Acquire)
    }

    /// The lines put at its prompt.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.lines.lock().expect("no test panics with it").clone()
    }
}

impl Program for Counted {
    fn end(&self) {
        self.ends.fetch_add(1, Ordering::AcqRel);
    }

    fn paste(&self, line: &str) -> Result<(), TellError> {
        if self.ends() > 0 {
            return Err(TellError::Ended);
        }
        self.lines.lock().expect("no test panics with it").push(line.to_owned());
        Ok(())
    }
}

/// The token of tile `tile` in these tests.
pub(crate) fn token(tile: u64) -> Token {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&tile.to_le_bytes());
    Token::new(bytes)
}

/// Starts a pretend Claude in tile `tile` of session `session`.
pub(crate) fn start(agents: &Agents, tile: u64, session: u32) -> (Shown, Arc<Counted>) {
    let seat = Seat {
        tile: TileId(tile),
        session: SessionId(session),
        name: agents.free_name(Preset::Claude),
        preset: Preset::Claude,
        host: None,
    };
    let shown = agents.sit(seat, token(tile)).expect("room for it");
    let program = Arc::new(Counted::default());
    agents.started(TileId(tile), program.clone());
    (shown, program)
}

/// A clock that moves when a test says so, and what waits on it.
#[derive(Clone, Default)]
pub(crate) struct Clock(Arc<Mutex<Waiting>>);

#[derive(Default)]
struct Waiting {
    now: Duration,
    /// What drops, and when.
    held: Vec<(Duration, Box<dyn Send>)>,
}

impl Clock {
    /// A table whose tiles are waited for on this clock.
    pub(crate) fn agents(&self) -> Agents {
        let waiting = Arc::clone(&self.0);
        Agents::with_timer(move |wait, held| {
            let mut waiting = waiting.lock().expect("no test panics with it");
            let due = waiting.now + Duration::from(wait);
            waiting.held.push((due, held));
        })
    }

    /// Moves on by `millis`: what was held until then drops.
    pub(crate) fn pass(&self, millis: u64) {
        let mut waiting = self.0.lock().expect("no test panics with it");
        waiting.now += Duration::from_millis(millis);
        let (now, held) = (waiting.now, std::mem::take(&mut waiting.held));
        let (due, later): (Vec<_>, Vec<_>) = held.into_iter().partition(|(at, _)| *at <= now);
        waiting.held = later;
        drop(waiting);
        drop(due);
    }
}
