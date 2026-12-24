//! How the connection of a tile's agent to the app stands, as the tile tells it without asking the agent (AI-30).

use super::{Agents, Entry, Number, Table, locked};
use crate::{Held, Seat, TileId, Token};
use core::net::IpAddr;
use core::task::Waker;
use futures_channel::oneshot;
use std::sync::{Mutex, Weak};
use sw_api_types::SessionTime;

/// Most connections one tile's agent has open at once. Its helpers may have one each; the rest of the app's room is for the
/// agents beside it.
pub const TILE_SESSIONS_MAX: usize = 8;

/// Most windows woken by one program's connections: more tiles than show one program.
const WAKERS_MAX: usize = 8;

/// The connection of a tile's agent to the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// No connection joined yet.
    Awaited {
        /// When the tile was first asked about it.
        since: SessionTime,
        /// A connection of the program is open, but has asked for nothing: it joins with its first request.
        is_open: bool,
    },
    /// The agent acts on the tile's project.
    Joined,
    /// It had joined, and its last connection ended while the program goes on.
    Lost,
}

/// Why a connection does not sit in a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldError {
    /// No running program that may connect this way has the token.
    Unknown,
    /// The program's token is held by the address that used it first.
    Elsewhere,
    /// The program has [TILE_SESSIONS_MAX] connections open.
    Full,
}

impl HoldError {
    /// It in words.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Unknown => "no tile runs an agent with its token here",
            Self::Elsewhere => "its token was used from another address before",
            Self::Full => "its tile has as many connections as one may have",
        }
    }
}

impl core::fmt::Display for HoldError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.text())
    }
}

impl core::error::Error for HoldError {}

/// The connections of one program.
#[derive(Default)]
pub(super) struct Links {
    /// The open ones; dropping one ends it.
    held: Vec<oneshot::Sender<()>>,
    /// The address on another PC that used the token first: no other may.
    from: Option<IpAddr>,
    is_joined: bool,
    since: Option<SessionTime>,
    /// The windows that show how it stands.
    wakers: Vec<Waker>,
}

impl Links {
    /// Takes out the open connections, for the caller to drop outside the table's lock.
    pub(super) fn close(&mut self) -> Vec<oneshot::Sender<()>> {
        core::mem::take(&mut self.held)
    }

    fn is_open(&self) -> bool {
        self.held.iter().any(|held| !held.is_canceled())
    }

    /// Notes one more connection. One after all others ended has yet to join, and is waited for anew.
    fn hold(&mut self) -> Result<oneshot::Receiver<()>, HoldError> {
        self.held.retain(|held| !held.is_canceled());
        if self.held.len() >= TILE_SESSIONS_MAX {
            return Err(HoldError::Full);
        }
        if self.held.is_empty() && self.is_joined {
            self.is_joined = false;
            self.since = None;
        }
        let (alive, ended) = oneshot::channel();
        self.held.push(alive);
        Ok(ended)
    }

    fn at(&mut self, now: SessionTime) -> Link {
        match (self.is_joined, self.is_open()) {
            (true, true) => Link::Joined,
            (true, false) => Link::Lost,
            (false, is_open) => Link::Awaited { since: *self.since.get_or_insert(now), is_open },
        }
    }

    /// Wakes `waker` at the next change.
    fn wake(&mut self, waker: &Waker) {
        if self.wakers.iter().any(|known| known.will_wake(waker)) {
            return;
        }
        if self.wakers.len() >= WAKERS_MAX {
            self.wakers.remove(0); // the oldest: its window may be gone
        }
        self.wakers.push(waker.clone());
    }
}

/// Dropped with a connection, after its end can be seen: the windows that show it are woken.
#[derive(Debug)]
pub(crate) struct Gone {
    /// Weak: a connection keeps no program of an app that is gone.
    table: Weak<Mutex<Table>>,
    number: Number,
}

impl Drop for Gone {
    fn drop(&mut self) {
        let Some(table) = self.table.upgrade() else { return };
        let wakers = locked(&table).numbered(self.number).map(|entry| core::mem::take(&mut entry.links.wakers));
        wakers.into_iter().flatten().for_each(Waker::wake); // outside the lock
    }
}

impl Agents {
    /// The seat of the running program with `token`, for a connection of it.
    ///
    /// # Errors
    ///
    /// [HoldError].
    pub fn hold(&self, token: &Token) -> Result<Held, HoldError> {
        self.hold_from(token, None)
    }

    /// As [Self::hold] for a connection from another PC (AI-32).
    ///
    /// # Errors
    ///
    /// [HoldError], of which [HoldError::Unknown] is also for a program that runs on this PC: its token has no business out
    /// there. [HoldError::Elsewhere] for another address than the first `from` that used the token.
    pub fn hold_outside(&self, token: &Token, from: IpAddr) -> Result<Held, HoldError> {
        self.hold_from(token, Some(from))
    }

    /// The token of the program on another PC that [Token::label] names so.
    pub fn labelled(&self, label: &str) -> Option<Token> {
        let table = locked(&self.table);
        let is_its = |entry: &&Entry| !entry.is_over && entry.seat.host.is_some() && entry.token.label() == label;
        table.entries.iter().find(is_its).map(|entry| entry.token.clone())
    }

    /// A connection of the program with `token`, `from` another PC or from this one.
    fn hold_from(&self, token: &Token, from: Option<IpAddr>) -> Result<Held, HoldError> {
        let mut table = locked(&self.table);
        let may = |seat: &Seat| from.is_none() || seat.host.is_some();
        let is_its = |entry: &&mut Entry| !entry.is_over && entry.token == *token && may(&entry.seat);
        let entry = table.entries.iter_mut().find(is_its).ok_or(HoldError::Unknown)?;
        if from.is_some_and(|from| entry.links.from.is_some_and(|first| first != from)) {
            return Err(HoldError::Elsewhere);
        }
        let ended = entry.links.hold()?;
        entry.links.from = entry.links.from.or(from);
        let gone = Gone {
            table: std::sync::Arc::downgrade(&self.table),
            number: entry.number,
        };
        let (seat, wakers) = (entry.seat.clone(), core::mem::take(&mut entry.links.wakers));
        drop(table);
        wakers.into_iter().for_each(Waker::wake);
        Ok(Held { seat, ended, _gone: gone })
    }

    /// Notes that a connection of the agent in `tile` joined the session and acts on the tile's project.
    pub fn joined(&self, tile: TileId) {
        let wakers = self.running(tile, |entry| {
            entry.links.is_joined = true;
            core::mem::take(&mut entry.links.wakers)
        });
        wakers.into_iter().flatten().for_each(Waker::wake);
    }

    /// How the connection of the agent in `tile` stands at `now`; `None` when none runs there. `waker` is woken once, at the
    /// next change.
    pub fn link(&self, tile: TileId, now: SessionTime, waker: &Waker) -> Option<Link> {
        self.running(tile, |entry| {
            entry.links.wake(waker);
            entry.links.at(now)
        })
    }
}
