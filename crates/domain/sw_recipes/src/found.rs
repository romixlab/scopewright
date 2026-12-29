//! What a step found, as a result keeps it: places by the names of columns, and within a size.

use crate::hand::Sent;
use eventfull_dataset::{Column, Columns, Unit};
use eventfull_step_api::{BandPair, FigureOwned, FindingsOwned, LimitOwned};
use eventfull_table_api::{BandOwned, ColumnAt, MarkAt, MarkOwned, Measure, NoteLevel, NoteOwned, Place};
use sw_items::recipe::{
    RECIPE_BAND_PAIRS_MAX, RecipeAboutOwned, RecipeBandOwned, RecipeBandPair, RecipeFigureOwned, RecipeLevel, RecipeLimitOwned,
    RecipeMarkOwned, RecipeMeasure, RecipeNoteOwned, RecipeStepDoneOwned,
};
use sw_step_tries::{AnswerRoom, Chosen, ITEMS_BYTES_MAX, said};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// Most bytes kept of a step, as an answer prints them: two of them fit in one.
pub(crate) const STEP_BYTES_MAX: Bytes<u64> = Bytes::new(ITEMS_BYTES_MAX.get() / 5 * 2);
/// The part of them that its settings may take, one of so many.
pub(crate) const SETTINGS_PART: usize = 2;
/// The part of the rest that its notes may take, one of so many: whether it converged is among them.
const NOTES_PART: usize = 2;
/// The part of what those left that figures may take, then limits, then bands; marks have the last.
const LISTS: usize = 4;

/// Names of the columns a finding is about.
pub(crate) struct Names<'a> {
    /// The tables that went in.
    pub(crate) sent: &'a [Sent],
    /// All the columns of each of them.
    pub(crate) tables: &'a [Columns],
    /// Those of the tables that came out.
    pub(crate) made: &'a [Columns],
}

impl Names<'_> {
    /// A column that went in.
    fn column(&self, at: ColumnAt) -> Option<&Column> {
        let table = usize::from(at.table);
        let column = self.sent.get(table)?.columns.get(usize::from(at.column))?;
        self.tables.get(table)?.get(*column).ok()
    }

    /// The name of a column that went in.
    fn sent(&self, at: ColumnAt) -> String {
        self.column(at).map_or_else(String::new, |column| column.name.clone())
    }

    /// What a note or a figure is about: a column that came out goes by the name the step gave it.
    fn about(&self, place: Place) -> RecipeAboutOwned {
        match place {
            Place::Column(at) => {
                let columns = self.made.get(usize::from(at.table));
                let column = columns.and_then(|columns| columns.iter().nth(usize::from(at.column)));
                column.map_or(RecipeAboutOwned::All, |column| RecipeAboutOwned::Column { says_name: said(&column.name) })
            }
            Place::Band(band) => RecipeAboutOwned::Band(Index::new(band)),
            Place::All | Place::Table(_) | Place::Unknown(_) => RecipeAboutOwned::All,
        }
    }
}

/// The units of the numbers of a band. A later step may change those of the column, so they are taken as the step ran.
#[derive(Debug, Clone, Default)]
pub(crate) struct BandUnits {
    /// Of its place and its width.
    pub(crate) across: Unit,
    /// Of its height.
    pub(crate) up: Unit,
}

/// The units of the bands of `findings`, in their order.
pub(crate) fn band_units(names: &Names<'_>, findings: &FindingsOwned) -> Vec<BandUnits> {
    let unit = |at| names.column(at).map(|column| column.unit.clone()).unwrap_or_default();
    let of = |band: &BandOwned| BandUnits { across: unit(band.across), up: unit(band.of) };
    findings.bands.iter().map(of).collect()
}

/// What the step `chosen` at `place` of the recipe was and found; `more` are sentences of the app.
pub(crate) fn done(
    (place, chosen): (Index<Item, u16>, &Chosen),
    names: &Names<'_>,
    findings: &FindingsOwned,
    more: Vec<String>,
) -> RecipeStepDoneOwned {
    let mut room = AnswerRoom::new(STEP_BYTES_MAX);
    let settings = chosen.settings().and_then(|settings| MaxLen::new(settings.to_owned()).ok()).unwrap_or_default();
    let app = more.into_iter().map(|text| RecipeNoteOwned {
        level: RecipeLevel::Told,
        about: RecipeAboutOwned::All,
        says_text: said(&text),
    });
    let found = Found {
        notes: app.chain(findings.notes.iter().map(|found| note(names, found))).collect(),
        figures: findings.figures.iter().map(|found| figure(names, found)).collect(),
        limits: findings.limits.iter().map(|found| limit(names, found)).collect(),
        bands: findings.bands.iter().map(|found| band(names, found)).collect(),
        marks: findings.marks.iter().map(|found| mark(names, found)).collect(),
    };
    let done = RecipeStepDoneOwned {
        step: place,
        says_label: said(&chosen.info().label),
        says_version: said(&chosen.module().version),
        says_settings: settings,
        notes: MaxLen::default(),
        figures: MaxLen::default(),
        bands: MaxLen::default(),
        marks: MaxLen::default(),
        left_out: Count::new(0),
        limits: MaxLen::default(),
        band_pairs: MaxLen::default(),
    };
    let mut done = fitted(done, found, &mut room);
    let pairs = findings.band_pairs.iter().map(pair).collect();
    done.band_pairs = MaxLen::new(of_bands(pairs, &done)).expect("at most as many were taken");
    done
}

/// Those of `pairs` whose bands are both among those kept in `done`.
fn of_bands(pairs: Vec<RecipeBandPair>, done: &RecipeStepDoneOwned) -> Vec<RecipeBandPair> {
    let is_kept = |band: Index<Item, u16>| usize::from(band.get()) < done.bands.len();
    let kept = pairs.into_iter().filter(|pair| is_kept(pair.one) && is_kept(pair.other));
    kept.take(RECIPE_BAND_PAIRS_MAX).collect()
}

/// Gives `done` the first of `pairs` that `room` holds. An answer does so once all else has its room.
pub(crate) fn put_pairs(done: &mut RecipeStepDoneOwned, pairs: Vec<RecipeBandPair>, room: &mut AnswerRoom) {
    let (first, _no_room) = room.first(of_bands(pairs, done).into_iter());
    done.band_pairs = first;
}

/// What a step found, as long as it is.
struct Found {
    notes: Vec<RecipeNoteOwned>,
    figures: Vec<RecipeFigureOwned>,
    limits: Vec<RecipeLimitOwned>,
    bands: Vec<RecipeBandOwned>,
    marks: Vec<RecipeMarkOwned>,
}

/// `done` with as much of what it holds as `room` takes, the rest counted. What was cut to that room before stays as it is.
/// The pairs of its bands are not cut: whoever answers takes them out before and [puts them back](put_pairs) last.
pub(crate) fn cut(mut done: RecipeStepDoneOwned, room: &mut AnswerRoom) -> RecipeStepDoneOwned {
    let found = Found {
        notes: core::mem::take(&mut done.notes).into_inner(),
        figures: core::mem::take(&mut done.figures).into_inner(),
        limits: core::mem::take(&mut done.limits).into_inner(),
        bands: core::mem::take(&mut done.bands).into_inner(),
        marks: core::mem::take(&mut done.marks).into_inner(),
    };
    fitted(done, found, room)
}

fn fitted(done: RecipeStepDoneOwned, found: Found, room: &mut AnswerRoom) -> RecipeStepDoneOwned {
    let mut own = room.part(SETTINGS_PART);
    let settings = Some(done.says_settings).filter(|settings| own.takes(settings)).unwrap_or_default();
    own.give_back(room);
    let mut left_out = done.left_out.get();
    RecipeStepDoneOwned {
        says_settings: settings,
        notes: kept(room, NOTES_PART, found.notes, &mut left_out),
        figures: kept(room, LISTS, found.figures, &mut left_out),
        limits: kept(room, LISTS - 1, found.limits, &mut left_out),
        bands: kept(room, LISTS - 2, found.bands, &mut left_out),
        marks: kept(room, 1, found.marks, &mut left_out),
        left_out: Count::new(left_out),
        ..done
    }
}

/// The first of `items` that a part of `room`, one of `parts`, holds; the others are counted.
fn kept<T: core::fmt::Debug, const MAX: usize>(
    room: &mut AnswerRoom,
    parts: usize,
    items: Vec<T>,
    left_out: &mut u32,
) -> MaxLen<Vec<T>, MAX> {
    let mut own = room.part(parts);
    let (items, left) = own.first(items.into_iter());
    own.give_back(room);
    *left_out = left_out.saturating_add(left.get());
    items
}

fn note(names: &Names<'_>, note: &NoteOwned) -> RecipeNoteOwned {
    RecipeNoteOwned {
        level: match note.level {
            NoteLevel::Told => RecipeLevel::Told,
            // one this version does not know is better looked at
            NoteLevel::Doubtful | NoteLevel::Unknown(_) => RecipeLevel::Doubtful,
            NoteLevel::Failed => RecipeLevel::Failed,
        },
        about: names.about(note.place),
        says_text: said(&note.text),
    }
}

fn figure(names: &Names<'_>, figure: &FigureOwned) -> RecipeFigureOwned {
    RecipeFigureOwned {
        says_name: said(&figure.name),
        says_unit: said(&figure.unit),
        about: names.about(figure.place),
        number: measure(figure.number),
    }
}

fn limit(names: &Names<'_>, limit: &LimitOwned) -> RecipeLimitOwned {
    RecipeLimitOwned {
        says_name: said(&limit.name),
        says_unit: said(&limit.unit),
        about: names.about(limit.place),
        at_most: limit.at_most,
        confidence: limit.confidence,
    }
}

fn band(names: &Names<'_>, band: &BandOwned) -> RecipeBandOwned {
    RecipeBandOwned {
        says_name: said(&band.name),
        says_across: said(&names.sent(band.across)),
        says_of: said(&names.sent(band.of)),
        place: measure(band.place),
        width: measure(band.width),
        height: measure(band.height),
        area: measure(band.area),
    }
}

const fn pair(pair: &BandPair) -> RecipeBandPair {
    RecipeBandPair {
        one: Index::new(pair.one),
        other: Index::new(pair.other),
        area_correlation: pair.area_correlation,
        height_correlation: pair.height_correlation,
    }
}

fn mark(names: &Names<'_>, mark: &MarkOwned) -> RecipeMarkOwned {
    let (from, to) = match mark.at {
        MarkAt::Point(at) => (at, None),
        MarkAt::Region(region) => (region.from, Some(region.to)),
        // the host refused one it does not know
        MarkAt::Unknown(_) => (f64::NAN, None),
    };
    RecipeMarkOwned {
        says_name: said(&mark.name),
        says_across: said(&names.sent(mark.across)),
        from,
        to,
    }
}

const fn measure(measure: Measure) -> RecipeMeasure {
    RecipeMeasure { value: measure.value, error: measure.error }
}
