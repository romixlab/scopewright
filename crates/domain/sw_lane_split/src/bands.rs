//! The values of one part laid along the time shown, reading a few items per point of the screen whatever the track holds.

use eventfull_time::Tick;
use std::sync::Arc;
use ww_si::Count;
use ww_si::units::Item;

/// Most items read that start within one point of the screen; what is past them is told as crowded.
pub const CROWD_MAX: Count<Item, u64> = Count::new(4);

/// The items of a lane, by their place in it.
pub trait Items {
    /// Why an item does not read.
    type Error;

    /// The places of the items: the first, and the one past the last. Both the same for a lane without items.
    fn places(&self) -> (u64, u64);

    /// The place of the first item that starts at or after `tick`, the one past the last when none does.
    ///
    /// # Errors
    ///
    /// The items do not read.
    fn at_or_after(&self, tick: Tick) -> Result<u64, Self::Error>;

    /// Where the item at `place` starts; `None` for one that cannot be read.
    ///
    /// # Errors
    ///
    /// The items do not read.
    fn start(&self, place: u64) -> Result<Option<Tick>, Self::Error>;

    /// Where the value of the item at `place`, which starts at `start`, is no longer known whatever comes next; `None`
    /// where only the next item ends it.
    fn held_to(&self, place: u64, start: Tick) -> Option<Tick>;
}

/// How long an item's value lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Until the next item.
    Next,
    /// For the moment of the item: a mark.
    Moment,
}

/// What reading a part of one item gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// The item has the part, and this is its word.
    Word(Arc<str>),
    /// The item does not have the part.
    Nothing,
    /// The item is read in a later frame.
    Later,
}

/// A stretch of a lane with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Band {
    /// Where it starts.
    pub from: Tick,
    /// Where it ends, the same tick for a mark.
    pub to: Tick,
    /// What it shows.
    pub shown: Shown,
}

/// What a [Band] shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// This word.
    Word(Arc<str>),
    /// More items than were read start here: only a closer look tells what they are.
    Crowded,
}

/// The bands of the time shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bands {
    /// The bands, in order of time, apart. Where the items do not have the part there is none.
    pub bands: Vec<Band>,
    /// Whether some items are left for a later frame.
    pub pending: bool,
}

impl Bands {
    /// Adds a band after the others, joined with the last where both say the same.
    fn push(&mut self, mut band: Band, hold: Hold) {
        if hold == Hold::Next {
            if let Some(last) = self.bands.last_mut() {
                band.from = band.from.max(last.to);
                if last.to >= band.from && last.shown == band.shown {
                    last.to = last.to.max(band.to);
                    return;
                }
            }
            if band.to <= band.from {
                return;
            }
        }
        self.bands.push(band);
    }
}

/// The bands of `items` over the points of the screen that `edges` part, in order of time, each item told by `told`.
///
/// # Errors
///
/// The items do not read.
pub fn bands<I: Items>(
    items: &I,
    edges: &[Tick],
    hold: Hold,
    mut told: impl FnMut(u64) -> Result<Told, I::Error>,
) -> Result<Bands, I::Error> {
    let (Some(first_edge), Some(last_edge)) = (edges.first(), edges.last()) else {
        return Ok(Bands::default());
    };
    let (first, end) = items.places();
    // the item before the window may hold into it
    let mut place = items.at_or_after(*first_edge)?.saturating_sub(1).max(first);
    let crowd = Crowd { edges, point: 0, items: Count::new(0) };
    let mut pass = Pass {
        items,
        hold,
        end,
        last_edge: *last_edge,
        crowd,
        out: Bands::default(),
    };
    while place < end {
        let Some(next) = pass.item(place, &mut told)? else { break };
        place = next;
    }
    Ok(pass.out)
}

/// One pass over the items of a window.
struct Pass<'a, I> {
    items: &'a I,
    hold: Hold,
    /// The place past the last item.
    end: u64,
    /// Where the window ends.
    last_edge: Tick,
    crowd: Crowd<'a>,
    out: Bands,
}

impl<I: Items> Pass<'_, I> {
    /// Adds what the item at `place` shows. The place to go on at; `None` past the window.
    fn item(&mut self, place: u64, told: &mut impl FnMut(u64) -> Result<Told, I::Error>) -> Result<Option<u64>, I::Error> {
        let next = place.saturating_add(1);
        let Some(from) = self.items.start(place)? else {
            return Ok(Some(next));
        };
        if from >= self.last_edge {
            return Ok(None);
        }
        let to = match self.hold {
            Hold::Next => ends(self.items, (place, from), (next < self.end).then_some(next))?.unwrap_or(self.last_edge),
            Hold::Moment => from,
        };
        if let Some(edge) = self.crowd.past(from).filter(|edge| to < *edge) {
            return self.crowded(from, edge, next).map(Some);
        }
        match told(place)? {
            Told::Word(word) => self.out.push(Band { from, to: to.min(self.last_edge), shown: Shown::Word(word) }, self.hold),
            Told::Nothing => {}
            Told::Later => self.out.pending = true,
        }
        Ok(Some(next))
    }

    /// Adds the crowd from `from` to `edge`, the end of its point. The place to go on at, `next` or later.
    fn crowded(&mut self, from: Tick, edge: Tick, next: u64) -> Result<u64, I::Error> {
        let after = self.items.at_or_after(edge)?;
        self.out.push(Band { from, to: edge, shown: Shown::Crowded }, Hold::Next);
        // the last item of the crowd holds past it
        let last = if self.hold == Hold::Next { after.saturating_sub(1) } else { after };
        Ok(last.max(next))
    }
}

/// Where the value of the item at `place`, which starts at `from`, ends: at the next item, or where it is no longer known.
fn ends<I: Items>(items: &I, (place, from): (u64, Tick), next: Option<u64>) -> Result<Option<Tick>, I::Error> {
    let after = match next {
        Some(next) => items.start(next)?,
        None => None,
    };
    let known = items.held_to(place, from);
    Ok(match (after, known) {
        (Some(after), Some(known)) => Some(after.min(known)),
        (after, known) => after.or(known),
    })
}

/// How many items were read that start within the same point of the screen.
struct Crowd<'a> {
    edges: &'a [Tick],
    /// The edge past the point.
    point: usize,
    items: Count<Item, u64>,
}

impl Crowd<'_> {
    /// Counts the item that starts at `from`. The end of its point where too many were read in it already.
    fn past(&mut self, from: Tick) -> Option<Tick> {
        let point = self.edges.partition_point(|edge| *edge <= from);
        if point != self.point {
            (self.point, self.items) = (point, Count::new(0));
        }
        self.items = Count::new(self.items.get().saturating_add(1));
        (self.items > CROWD_MAX).then(|| self.edges.get(point).copied()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::convert::Infallible;

    /// Items at these ticks, known to the end of `known`.
    struct Made {
        starts: Vec<i64>,
        known: Option<i64>,
        read: Cell<u64>,
    }

    impl Made {
        fn at(starts: impl IntoIterator<Item = i64>) -> Self {
            Self {
                starts: starts.into_iter().collect(),
                known: None,
                read: Cell::new(0),
            }
        }

        fn place(index: usize) -> u64 {
            u64::try_from(index).expect("few items")
        }

        fn index(place: u64) -> usize {
            usize::try_from(place).expect("few items")
        }

        /// The bands over `edges`, each item told as its start modulo 3, one of 2 as without the part.
        fn bands(&self, edges: &[i64], hold: Hold) -> Vec<(i64, i64, String)> {
            let edges: Vec<Tick> = edges.iter().copied().map(Tick).collect();
            let told = |place| {
                self.read.set(self.read.get() + 1);
                Ok::<_, Infallible>(match self.starts[Self::index(place)].rem_euclid(3) {
                    2 => Told::Nothing,
                    rest => Told::Word(rest.to_string().into()),
                })
            };
            let bands = bands(self, &edges, hold, told).expect("it reads");
            let shown = |shown| match shown {
                Shown::Word(word) => word.to_string(),
                Shown::Crowded => "crowded".to_owned(),
            };
            bands.bands.into_iter().map(|band| (band.from.0, band.to.0, shown(band.shown))).collect()
        }
    }

    impl Items for Made {
        type Error = Infallible;

        fn places(&self) -> (u64, u64) {
            (0, Self::place(self.starts.len()))
        }

        fn at_or_after(&self, tick: Tick) -> Result<u64, Infallible> {
            Ok(Self::place(self.starts.partition_point(|start| *start < tick.0)))
        }

        fn start(&self, place: u64) -> Result<Option<Tick>, Infallible> {
            Ok(self.starts.get(Self::index(place)).copied().map(Tick))
        }

        fn held_to(&self, _place: u64, _start: Tick) -> Option<Tick> {
            self.known.map(Tick)
        }
    }

    fn word(from: i64, to: i64, word: &str) -> (i64, i64, String) {
        (from, to, word.to_owned())
    }

    #[test]
    fn a_value_holds_until_the_next_item_and_nothing_leaves_a_gap() {
        // told as 0, 1, nothing, 0
        let made = Made::at([0, 10, 20, 30]);
        assert_eq!(made.bands(&[0, 20, 40], Hold::Next), [word(0, 10, "0"), word(10, 20, "1"), word(30, 40, "0")]);
    }

    #[test]
    fn the_item_before_the_window_holds_into_it() {
        assert_eq!(Made::at([0, 30]).bands(&[12, 20], Hold::Next), [word(0, 20, "0")]);
    }

    #[test]
    fn the_same_value_again_is_one_band() {
        assert_eq!(Made::at([0, 3, 6]).bands(&[0, 10], Hold::Next), [word(0, 10, "0")]);
    }

    #[test]
    fn a_value_ends_where_it_is_no_longer_known() {
        let made = Made { known: Some(15), ..Made::at([10]) };
        assert_eq!(made.bands(&[0, 40], Hold::Next), [word(10, 15, "1")]);
    }

    #[test]
    fn a_mark_stands_at_its_item_alone() {
        assert_eq!(Made::at([0, 10, 20]).bands(&[0, 40], Hold::Moment), [word(0, 0, "0"), word(10, 10, "1")]);
    }

    #[test]
    fn a_million_items_are_read_a_few_per_point() {
        let made = Made::at(0..1_000_000);
        let edges: Vec<i64> = (0..=100).map(|point| point * 10_000).collect();
        for hold in [Hold::Next, Hold::Moment] {
            made.read.set(0);
            let bands = made.bands(&edges, hold);
            assert!(made.read.get() <= 100 * (CROWD_MAX.get() + 1), "{} items were read", made.read.get());
            assert!(bands.iter().any(|(_, _, shown)| shown == "crowded"), "it says that not every item was read");
        }
    }

    #[test]
    fn no_items_and_no_window_are_no_bands() {
        assert!(Made::at([]).bands(&[0, 10], Hold::Next).is_empty());
        assert!(Made::at([1]).bands(&[], Hold::Next).is_empty());
    }
}
