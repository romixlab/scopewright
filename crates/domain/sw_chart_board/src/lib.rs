//! The open chart tiles of the app, as commands reach them (TL-375).
//!
//! A chart opens as any view of a track does, by its kind and its track. What it shows goes another way: the command
//! leaves the description on the [Board], and the tile that opens on that track takes it.
//!
//! A chart of a table does the same on a board of its own, with the tile of the table (DATA-21). Both boards count their
//! tiles together, so a number is that of one chart.

mod table;

pub use table::TableSpec;

use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use sw_api_types::TrackRef;
use sw_chart_tracks::Spec;

/// Most descriptions that wait for their tile; past them the oldest is dropped, and its tile opens as a plain one.
pub const WAITING_MAX: usize = 32;

/// The number of an open chart, its own while the app runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChartNumber(pub u32);

/// The description of what a chart tile shows.
pub trait Described: Clone + core::fmt::Debug + PartialEq {
    /// What its tile opens on.
    type At: Clone + core::fmt::Debug + PartialEq;

    /// What its tile opens on; `None` for one that opens on nothing.
    fn at(&self) -> Option<Self::At>;
}

impl Described for Spec {
    type At = TrackRef;

    fn at(&self) -> Option<TrackRef> {
        self.from.first().map(|from| from.track)
    }
}

/// The open chart tiles that descriptions `S` tell of.
#[derive(Debug)]
pub struct Board<S: Described = Spec> {
    /// The number of the last tile, of all boards together.
    last: Arc<AtomicU32>,
    open: Mutex<Open<S>>,
}

#[derive(Debug)]
struct Open<S: Described> {
    tiles: Vec<Weak<ChartTile<S>>>,
    waiting: VecDeque<Waiting<S>>,
}

/// A description that waits for the tile that opens on `at`.
#[derive(Debug)]
struct Waiting<S: Described> {
    number: ChartNumber,
    at: Option<S::At>,
    spec: S,
}

/// An open chart: its tile holds it for as long as it is open.
#[derive(Debug)]
pub struct ChartTile<S = Spec> {
    number: ChartNumber,
    state: Mutex<State<S>>,
}

#[derive(Debug)]
struct State<S> {
    shown: Shown<S>,
    wanted: Option<S>,
}

/// What a chart tile shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown<S = Spec> {
    /// Its description; `None` while it has none.
    pub chart: Option<S>,
    /// What was read from the chart, once it is computed.
    pub read: Option<Value>,
    /// Why there is no chart, if there is none.
    pub problem: Option<String>,
}

impl<S> Default for Shown<S> {
    /// No chart yet.
    fn default() -> Self {
        Self { chart: None, read: None, problem: None }
    }
}

/// No chart of this number is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotOpen(pub ChartNumber);

impl core::fmt::Display for NotOpen {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "no chart {} is open", self.0.0)
    }
}

impl core::error::Error for NotOpen {}

/// What `mutex` holds. Each change of it is one assignment, so one that a panic left is whole.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Board {
    /// The board of the charts of tracks, without a tile.
    fn default() -> Self {
        Self::counting(Arc::default())
    }
}

impl<S: Described> Board<S> {
    fn counting(last: Arc<AtomicU32>) -> Self {
        let open = Open { tiles: Vec::new(), waiting: VecDeque::new() };
        Self { last, open: Mutex::new(open) }
    }

    /// A board for descriptions of another type, whose tiles count on with those of this one.
    #[must_use]
    pub fn beside<T: Described>(&self) -> Board<T> {
        Board::counting(Arc::clone(&self.last))
    }

    fn next(&self) -> ChartNumber {
        ChartNumber(self.last.fetch_add(1, Ordering::Relaxed).wrapping_add(1))
    }

    /// Leaves `spec` for the next tile that opens on what it is of, and says which number that tile has.
    pub fn leave(&self, spec: S) -> ChartNumber {
        let mut open = locked(&self.open);
        if open.waiting.len() >= WAITING_MAX {
            open.waiting.pop_front();
        }
        let number = self.next();
        open.waiting.push_back(Waiting { number, at: spec.at(), spec });
        number
    }

    /// Takes back what was left for the tile of `number`, which did not open.
    pub fn take_back(&self, number: ChartNumber) {
        locked(&self.open).waiting.retain(|waiting| waiting.number != number);
    }

    /// The tile that opened on `at`, with the description left for it; a tile that has its own passes nothing.
    pub fn open(&self, at: Option<S::At>) -> (Arc<ChartTile<S>>, Option<S>) {
        self.opened(|waiting| at.is_some() && waiting.at == at)
    }

    /// The tile that opened on nothing and has no description of its own, with the one left for it: a chart that is of a file.
    pub fn open_bare(&self) -> (Arc<ChartTile<S>>, Option<S>) {
        self.opened(|waiting| waiting.at.is_none())
    }

    /// The tile that takes the first description that `is_for` it.
    fn opened(&self, is_for: impl Fn(&Waiting<S>) -> bool) -> (Arc<ChartTile<S>>, Option<S>) {
        let mut open = locked(&self.open);
        let at = open.waiting.iter().position(is_for);
        let (number, spec) = match at.and_then(|at| open.waiting.remove(at)) {
            Some(Waiting { number, spec, .. }) => (number, Some(spec)),
            None => (self.next(), None),
        };
        let state = State { shown: Shown::default(), wanted: None };
        let tile = Arc::new(ChartTile { number, state: Mutex::new(state) });
        open.tiles.retain(|tile| tile.strong_count() > 0);
        open.tiles.push(Arc::downgrade(&tile));
        (tile, spec)
    }

    /// Every open chart, in the order they opened.
    pub fn tiles(&self) -> Vec<Arc<ChartTile<S>>> {
        locked(&self.open).tiles.iter().filter_map(Weak::upgrade).collect()
    }

    /// What the chart of `number` shows, also one whose tile is about to open.
    pub fn spec(&self, number: ChartNumber) -> Option<S> {
        let open = locked(&self.open);
        if let Some(waiting) = open.waiting.iter().find(|waiting| waiting.number == number) {
            return Some(waiting.spec.clone());
        }
        let tile = open.tiles.iter().filter_map(Weak::upgrade).find(|tile| tile.number == number);
        drop(open);
        tile?.shown().chart
    }

    /// Has the chart of `number` show `spec`, also one whose tile is about to open.
    ///
    /// # Errors
    ///
    /// [NotOpen] where no such chart is open.
    pub fn set(&self, number: ChartNumber, spec: S) -> Result<(), NotOpen> {
        // one lock for both: a tile that opens meanwhile takes what waits before or after, never what was replaced
        let mut open = locked(&self.open);
        if let Some(waiting) = open.waiting.iter_mut().find(|waiting| waiting.number == number) {
            waiting.spec = spec;
            return Ok(());
        }
        let tile = open.tiles.iter().filter_map(Weak::upgrade).find(|tile| tile.number == number);
        drop(open);
        locked(&tile.ok_or(NotOpen(number))?.state).wanted = Some(spec);
        Ok(())
    }
}

impl<S: Clone> ChartTile<S> {
    /// Its number.
    pub fn number(&self) -> ChartNumber {
        self.number
    }

    /// What it shows.
    pub fn shown(&self) -> Shown<S> {
        locked(&self.state).shown.clone()
    }

    /// The tile shows `shown` now.
    pub fn show(&self, shown: Shown<S>) {
        locked(&self.state).shown = shown;
    }

    /// What the commands since the last call want it to show.
    pub fn take(&self) -> Option<S> {
        locked(&self.state).wanted.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{ProjectId, RunId, TrackId};
    use sw_chart_tracks::ChartKind;

    fn track(track: u64) -> TrackRef {
        TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(track) }
    }

    #[test]
    fn a_description_waits_for_the_tile_of_its_track() {
        let board = Board::default();
        let (load, ladder) = (Spec::new(ChartKind::BusLoad, track(1)), Spec::new(ChartKind::MessageLadder, track(1)));
        let number = board.leave(load.clone());
        let taken_back = board.leave(ladder);
        assert_eq!(board.open(Some(track(2))).1, None, "another track's");
        assert_eq!(board.open(None).1, None, "a saved tile has its own");
        let (tile, spec) = board.open(Some(track(1)));
        assert_eq!((tile.number(), spec), (number, Some(load)));
        board.take_back(taken_back);
        assert_eq!(board.open(Some(track(1))).1, None, "taken back");
    }

    #[test]
    fn a_chart_is_set_by_its_number_while_it_is_open() {
        let board = Board::default();
        let (first, _) = board.open(None);
        let (second, _) = board.open(None);
        let spec = Spec::new(ChartKind::BusLoad, track(1));
        board.set(second.number(), spec.clone()).expect("it is open");
        assert_eq!((first.take(), second.take(), second.take()), (None, Some(spec.clone()), None));
        let number = second.number();
        drop(second);
        assert_eq!(board.set(number, spec), Err(NotOpen(number)));
        assert_eq!(board.tiles().len(), 1);
    }

    #[test]
    fn a_chart_is_set_before_its_tile_is_there() {
        let board = Board::default();
        let number = board.leave(Spec::new(ChartKind::BusLoad, track(1)));
        let ladder = Spec::new(ChartKind::MessageLadder, track(2));
        board.set(number, ladder.clone()).expect("it waits");
        assert_eq!(board.spec(number), Some(ladder.clone()));
        assert_eq!(board.open(Some(track(1))).1, Some(ladder), "by the track it opens on");
    }

    #[test]
    fn a_chart_of_a_file_waits_for_a_tile_without_a_track() {
        let board = Board::default();
        let smith = Spec::of_file(ChartKind::Smith, "/bench/amplifier.s2p");
        let number = board.leave(smith.clone());
        assert_eq!(board.open(None).1, None, "a saved tile has its own");
        assert_eq!(board.open(Some(track(1))).1, None);
        let (tile, spec) = board.open_bare();
        assert_eq!((tile.number(), spec), (number, Some(smith)));
        assert_eq!(board.open_bare().1, None);
    }

    #[test]
    fn charts_of_tables_wait_apart_and_count_on() {
        let tracks = Board::default();
        let tables: Board<TableSpec> = tracks.beside();
        let fit = |project: u8, path: &str| {
            let json = format!(r#"{{"chart": 1, "kind": "fit", "data": {{"table": "{path}"}}}}"#);
            let chart = sw_chart_tables::TableChart::read(&json).expect("a document");
            TableSpec { project: ProjectId([project; 16]), chart }
        };
        let of_track = tracks.leave(Spec::new(ChartKind::BusLoad, track(1)));
        let of_table = tables.leave(fit(1, "data/iv"));
        assert_ne!(of_track, of_table, "a number is that of one chart");
        assert_eq!(tables.open(fit(2, "data/iv").at()).1, None, "of another project");
        assert_eq!(tables.open(fit(1, "data/cv").at()).1, None, "of another table");
        let (tile, left) = tables.open(fit(1, "data/iv").at());
        assert_eq!((tile.number(), left), (of_table, Some(fit(1, "data/iv"))));
        assert!(tracks.open(Some(track(1))).1.is_some());
    }

    #[test]
    fn descriptions_nobody_takes_have_a_limit() {
        let board = Board::default();
        for n in 0..=WAITING_MAX as u64 {
            board.leave(Spec::new(ChartKind::BusLoad, track(n)));
        }
        assert_eq!(board.open(Some(track(0))).1, None, "the oldest went");
        assert!(board.open(Some(track(1))).1.is_some());
    }
}
