//! What a shared stream keeps of its items, and where a reader stands in them.

use std::collections::VecDeque;
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// Most items kept of one stream. A reader further behind goes on with the newest and is told what it missed.
pub const SHARED_ITEMS_MAX: Count<Item, u64> = Count::new(65_536);

/// Most bytes of items kept of one stream; the oldest go first.
pub const SHARED_BYTES_MAX: Bytes<u64> = Bytes::new(8 * 1_024 * 1_024);

/// The number of an item among all the stream gave since it was opened.
pub(super) type Nth = Index<Item, u64>;

/// What the stream gave.
#[derive(Clone, Debug)]
pub(super) enum Piece {
    /// An item of a plain stream.
    Plain(Vec<u8>),
    /// An item of a counted or reliable stream.
    Positioned(Positioned<Vec<u8>>),
    /// An error in place of an item.
    Broken(Arc<Error>),
}

impl Piece {
    fn size(&self) -> u64 {
        let bytes = match self {
            Self::Plain(bytes) | Self::Positioned(Positioned::Item { value: bytes, .. }) => bytes.len(),
            Self::Positioned(_) | Self::Broken(_) => 0,
        };
        u64::try_from(bytes).expect("a length in memory fits u64")
    }

    /// The first position of a piece of the live run, and the position after it.
    fn live(&self) -> Option<(u64, u64)> {
        match self {
            Self::Positioned(
                Positioned::Item { run: Run::Live, pos: at, units, .. } | Positioned::Gap { run: Run::Live, at, units, .. },
            ) => {
                // the device's own numbers: a wrong one ends at the last position there is
                Some((*at, at.saturating_add(*units)))
            }
            _ => None,
        }
    }

    /// Whether it belongs to the backfill run, which only a reader from before the resume follows.
    pub(super) fn is_backfill(&self) -> bool {
        matches!(
            self,
            Self::Positioned(
                Positioned::Item { run: Run::Backfill, .. } | Positioned::Gap { run: Run::Backfill, .. } | Positioned::BackfillDone
            )
        )
    }
}

/// The last items of a stream.
#[derive(Debug, Default)]
pub(super) struct Kept {
    pieces: VecDeque<Piece>,
    /// The number of the first one kept.
    first: Nth,
    bytes: u64,
}

/// What a reader finds at a number.
pub(super) enum At {
    /// The piece there.
    Piece(Piece),
    /// It is kept no more, with this many after it.
    Gone(Count<Item, u64>),
    /// It has not come yet.
    Ahead,
}

impl Kept {
    /// The number of the first piece kept.
    pub(super) fn first(&self) -> Nth {
        self.first
    }

    /// The number of the next piece to come.
    pub(super) fn end(&self) -> Nth {
        self.first + self.len()
    }

    fn len(&self) -> Count<Item, u64> {
        Count::new(u64::try_from(self.pieces.len()).expect("a length in memory fits u64"))
    }

    pub(super) fn at(&self, nth: Nth) -> At {
        let Some(place) = nth.checked_distance(self.first) else {
            return At::Gone(self.first - nth);
        };
        let piece = usize::try_from(place.get()).ok().and_then(|place| self.pieces.get(place));
        piece.cloned().map_or(At::Ahead, At::Piece)
    }

    pub(super) fn push(&mut self, piece: Piece) {
        self.bytes += piece.size();
        self.pieces.push_back(piece);
        while self.len() > SHARED_ITEMS_MAX || self.bytes > SHARED_BYTES_MAX.get() {
            let Some(oldest) = self.pieces.pop_front() else { return };
            self.bytes -= oldest.size();
            self.first += Count::<Item, u64>::new(1);
        }
    }

    // spirit-level: allow(exact-units-plain-number) a position in the units the device counts, plain in its cursor and in every piece
    /// The first piece kept of the session the stream is in now that ends after the position `pos`, with its position.
    fn since(&self, pos: u64) -> Option<(Nth, u64)> {
        let mut found = None;
        for (nth, piece) in (self.first.get()..self.end().get()).rev().zip(self.pieces.iter().rev()) {
            if matches!(piece, Piece::Positioned(Positioned::Session(_))) {
                break;
            }
            match piece.live() {
                Some((at, end)) if end > pos => found = Some((Nth::new(nth), at)),
                Some(_) => break,
                None => {}
            }
        }
        found
    }
}

/// Where a counted or reliable stream, or a reader of it, stands.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Place {
    session: Option<Session>,
    /// The position after the last live item.
    next: u64,
    /// The link went down and did not come back.
    is_down: bool,
    /// A backfill run is under way.
    is_backfilling: bool,
}

/// How a reader starts: with these pieces, then with those kept from a number on.
pub(super) struct Start {
    pub(super) pieces: VecDeque<Piece>,
    pub(super) nth: Nth,
    /// The backfill run under way is not the reader's.
    pub(super) skips_backfill: bool,
}

impl Place {
    /// Moves on past `piece`.
    pub(super) fn pass(&mut self, piece: &Piece) {
        if let Some((_, end)) = piece.live() {
            self.next = end;
            return;
        }
        match piece {
            Piece::Positioned(Positioned::Session(session)) => {
                *self = Self {
                    session: Some(*session),
                    next: session.live_from,
                    is_down: false,
                    is_backfilling: session.resume_from.is_some(),
                };
            }
            Piece::Positioned(Positioned::BackfillDone) => self.is_backfilling = false,
            Piece::Positioned(Positioned::Disconnected) => self.is_down = true,
            _ => {}
        }
    }

    /// The start of a reader that comes while the stream stands here, with what is `kept` of it: at the next item, or
    /// at the cursor `from` as far back as that is kept. `None` before the stream told its session.
    pub(super) fn start(&self, kept: &Kept, from: Option<Cursor>) -> Option<Start> {
        let session = self.session?;
        let ended = from.map(|from| from.session).filter(|from| *from != session.session);
        let wanted = from.filter(|_| ended.is_none()).map(|from| from.pos);
        let found = wanted.and_then(|pos| kept.since(pos));
        let (nth, live_from) = found.unwrap_or((kept.end(), self.next));
        let told = Session { live_from, resume_from: None, ended, ..session };
        let mut pieces = vec![Positioned::Session(told)];
        if let Some(missing) = wanted.filter(|pos| *pos < live_from) {
            pieces.push(gap(missing, live_from, Cause::Store));
        }
        if self.is_down && found.is_none() {
            pieces.push(Positioned::Disconnected);
        }
        Some(Start {
            pieces: pieces.into_iter().map(Piece::Positioned).collect(),
            nth,
            skips_backfill: self.is_backfilling,
        })
    }

    /// What a reader that stands here is told in place of the pieces it missed, the stream standing at `now`.
    pub(super) fn missed(&self, now: &Self) -> VecDeque<Piece> {
        let mut pieces = Vec::new();
        let goes_on = |was: &Session, is: &Session| was.session == is.session && self.next <= now.next;
        match (&self.session, &now.session) {
            (Some(was), Some(is)) if goes_on(was, is) => pieces.push(gap(self.next, now.next, Cause::Host)),
            (_, Some(is)) => {
                let told = Session { live_from: now.next, resume_from: None, ended: None, ..*is };
                pieces.push(Positioned::Session(told));
            }
            (_, None) => {}
        }
        if now.is_down {
            pieces.push(Positioned::Disconnected);
        }
        pieces.into_iter().map(Piece::Positioned).collect()
    }

    /// Whether a backfill run is under way.
    pub(super) fn is_backfilling(&self) -> bool {
        self.is_backfilling
    }
}

/// The live positions from `at` up to `end` as missing by `cause`.
fn gap(at: u64, end: u64, cause: Cause) -> Positioned<Vec<u8>> {
    let units = end.checked_sub(at).expect("a gap ends after it starts");
    Positioned::Gap { run: Run::Live, at, units, cause }
}
