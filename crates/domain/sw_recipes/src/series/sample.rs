//! What a recipe came to on one table, as the summary needs it: its numbers with their units, and what is in doubt.

use super::marks::{MarksFound, figures_of_all};
use crate::found::BandUnits;
use crate::run::Ran;
use eventfull_dataset::{Conditions, Unit};
use sw_data_api::RecipesErrorOwned;
use sw_items::recipe::{RecipeAboutOwned, RecipeBandOwned, RecipeLevel, RecipeMeasure, RecipeStepDoneOwned};
use ww_si::units::Item;
use ww_si::{Count, Index, Ppm};

/// Most numbers taken of one table: bands, figures and limits, of each. One that has more says so in its notes.
const NUMBERS_MAX: usize = 400;
/// Most notes taken of one table.
const NOTES_MAX: usize = 100;

/// A step of the recipe, and a band among those it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BandAt {
    pub(crate) step: Index<Item, u16>,
    pub(crate) band: Index<Item, u16>,
}

/// A band of a table.
#[derive(Debug, Clone)]
pub(crate) struct BandFound {
    pub(crate) at: BandAt,
    pub(crate) units: BandUnits,
    pub(crate) band: RecipeBandOwned,
}

/// What a number of a table is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum About {
    All,
    Column(String),
    Band(BandAt),
}

/// A single number of a table.
#[derive(Debug, Clone)]
pub(crate) struct FigureFound {
    pub(crate) step: Index<Item, u16>,
    pub(crate) name: String,
    pub(crate) about: About,
    pub(crate) unit: Unit,
    pub(crate) number: RecipeMeasure,
}

/// The most a number of a table can be that did not show.
#[derive(Debug, Clone)]
pub(crate) struct LimitFound {
    pub(crate) step: Index<Item, u16>,
    pub(crate) name: String,
    pub(crate) about: About,
    pub(crate) unit: Unit,
    pub(crate) at_most: f64,
    pub(crate) confidence: Ppm<u32>,
}

/// A sentence that the row of a table has among its notes.
#[derive(Debug, Clone)]
pub(crate) struct Note {
    /// The name of its step; empty for a sentence of the app.
    pub(crate) by: String,
    pub(crate) about: About,
    pub(crate) text: String,
}

/// One table that the recipe ran on, or failed on.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sample {
    /// Its path.
    pub(crate) table: String,
    /// What it was measured under; `None` where the table cannot be read.
    pub(crate) conditions: Option<Conditions>,
    pub(crate) bands: Vec<BandFound>,
    pub(crate) figures: Vec<FigureFound>,
    pub(crate) limits: Vec<LimitFound>,
    /// How many marks each step made that ran on it.
    pub(crate) marks: Vec<MarksFound>,
    pub(crate) notes: Vec<Note>,
}

impl Sample {
    /// The table at `path`, on which the recipe made nothing for the reason `why`.
    pub(crate) fn failed(path: &str, conditions: Option<Conditions>, why: &RecipesErrorOwned) -> Self {
        let mut sample = Self { table: path.to_owned(), conditions, ..Self::default() };
        sample.says(format!("Failed: {why}"));
        sample
    }

    /// The table at `path`, on which the recipe came to `ran`.
    pub(crate) fn of(path: &str, conditions: Option<Conditions>, ran: &Ran) -> Self {
        let mut sample = Self { table: path.to_owned(), conditions, ..Self::default() };
        for ((done, units), marks) in ran.done.iter().zip(&ran.units).zip(&ran.marks) {
            sample.take(done, units, *marks);
        }
        let mut more = 0;
        for left in [
            cut(&mut sample.bands, NUMBERS_MAX),
            cut(&mut sample.figures, NUMBERS_MAX),
            cut(&mut sample.limits, NUMBERS_MAX),
            cut(&mut sample.notes, NOTES_MAX),
        ] {
            more += left;
        }
        if more > 0 {
            sample.says(format!("{more} findings had no room in the summary."));
        }
        sample
    }

    /// Adds a sentence of the app to its notes.
    pub(crate) fn says(&mut self, text: String) {
        self.notes.push(Note { by: String::new(), about: About::All, text });
    }

    /// Adds what the step `done` found, its bands in `units` and as many marks as `marks`.
    fn take(&mut self, done: &RecipeStepDoneOwned, units: &[BandUnits], marks: Count<Item, u32>) {
        let step = done.step;
        let bands = (0_u16..).zip(done.bands.iter()).zip(units).map(|((band, found), units)| BandFound {
            at: BandAt { step, band: Index::new(band) },
            units: units.clone(),
            band: found.clone(),
        });
        self.bands.extend(bands);
        self.marks.push(MarksFound::of(done, marks));
        self.figures.extend(figures_of_all(done).map(|figure| FigureFound {
            step,
            name: figure.says_name.as_str().to_owned(),
            about: about(step, &figure.about),
            unit: Unit::from(figure.says_unit.as_str()),
            number: figure.number,
        }));
        self.limits.extend(done.limits.iter().map(|limit| LimitFound {
            step,
            name: limit.says_name.as_str().to_owned(),
            about: about(step, &limit.about),
            unit: Unit::from(limit.says_unit.as_str()),
            at_most: limit.at_most,
            confidence: limit.confidence,
        }));
        let doubts = done.notes.iter().filter(|note| note.level != RecipeLevel::Told);
        self.notes.extend(doubts.map(|note| Note {
            by: done.says_label.as_str().to_owned(),
            about: about(step, &note.about),
            text: note.says_text.as_str().to_owned(),
        }));
        if done.left_out.get() > 0 {
            let text = format!("{} findings of this step are not kept.", done.left_out.get());
            self.notes.push(Note { by: done.says_label.as_str().to_owned(), about: About::All, text });
        }
    }
}

/// Leaves the first `max` of `items`; how many went.
fn cut<T>(items: &mut Vec<T>, max: usize) -> usize {
    let more = items.len().saturating_sub(max);
    items.truncate(max);
    more
}

fn about(step: Index<Item, u16>, about: &RecipeAboutOwned) -> About {
    match about {
        RecipeAboutOwned::Column { says_name } => About::Column(says_name.as_str().to_owned()),
        RecipeAboutOwned::Band(band) => About::Band(BandAt { step, band: *band }),
        RecipeAboutOwned::All | RecipeAboutOwned::Unknown(_) => About::All,
    }
}
