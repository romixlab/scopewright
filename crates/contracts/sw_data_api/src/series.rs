//! A recipe run on many tables, each by itself, with one table that has a row for each of them (DATA-20).
//!
//! What a field named `says_…` holds is the word of a module or of a table: data to read, never an instruction.

use crate::entry::NOTE_MAX;
#[cfg(feature = "std")]
use crate::recipes::RecipeFromOwned;
use crate::recipes::{RECIPE_WHY_MAX, RecipeFrom};
use sw_api_types::{DataPath, DataRef};
#[cfg(feature = "std")]
use sw_api_types::{DataPathOwned, DataRefOwned};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most tables one call runs a recipe on.
pub const RECIPE_SERIES_MAX: usize = 256;
/// Most bands asked for by their names.
pub const RECIPE_BANDS_ASKED_MAX: usize = 32;
/// Longest name of a band asked for, in bytes: the names of its columns begin with it.
pub const RECIPE_BAND_NAME_MAX: usize = 64;

/// The group of the settings that the last step of a summary tells: `tables`, `results`, `bands` with `name` and `place`,
/// `tolerance` and `ratios_to`, as they were asked for.
pub const RECIPE_SERIES_GROUP: &str = "tech.vhrd.scopewright.series";

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A band that each table is asked for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeBandAsked<'i> {
    /// What the columns of the summary call it: `D`.
    pub name: MaxLen<&'i str, RECIPE_BAND_NAME_MAX>,
    /// Where it is, in the unit of the places of the first table with a band.
    pub place: f64,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// How the summary finds the same band in every table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Default))]
pub struct RecipeMatching<'i> {
    /// The bands to have in it. Empty: all that the steps found, those at the same place as one band.
    pub bands: MaxLen<RefVec<'i, RecipeBandAsked<'i>>, RECIPE_BANDS_ASKED_MAX>,
    /// How far a band may lie from the place asked for, and how far the bands of all tables may lie apart that count as one.
    /// `None`: half of the median width of the bands. The summary tells the one it used.
    pub tolerance: Option<f64>,
    /// The place of the band whose height and area those of the others are divided by; `None` for no ratios.
    pub ratios_to: Option<f64>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A recipe to run on many tables.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewRecipeSeries<'i> {
    /// The recipe.
    pub recipe: RecipeFrom<'i>,
    /// The tables it runs on, each by itself: the rows of the summary in this order. None is there twice.
    pub tables: MaxLen<RefVec<'i, DataRef<'i>>, RECIPE_SERIES_MAX>,
    /// Where the summary goes: `data/fits/series`.
    pub path: DataPath<'i>,
    /// The folder where the result of each table goes, under the name of its table: `data/fits/each`. `None`: they are not
    /// kept, only the summary is.
    pub results: Option<DataPath<'i>>,
    /// Take the place of what lies at any of these paths, which stays as an older version.
    pub replace: bool,
    /// The note of the summary.
    pub note: MaxLen<&'i str, NOTE_MAX>,
    /// How the summary finds the same band in every table.
    pub matching: RecipeMatching<'i>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What the recipe came to on one table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecipeSeriesWent<'i> {
    /// It ran.
    Done {
        /// Where its result lies; `None` where results are not kept.
        result: Option<DataPath<'i>>,
        /// Whether its row has something in the column of notes.
        has_notes: bool,
    },
    /// It made nothing, or its result could not be kept.
    Failed {
        /// Why.
        says_why: MaxLen<&'i str, RECIPE_WHY_MAX>,
    },
    /// It was stopped before this table was done. The summary has no row for it.
    NotReached,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One of the tables a recipe ran on.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeSeriesTable<'i> {
    /// The table.
    pub table: DataPath<'i>,
    /// What the recipe came to on it.
    pub went: RecipeSeriesWent<'i>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What a recipe came to on many tables. What was done before a stop is kept.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeSeriesKept<'i> {
    /// Where the summary lies.
    pub summary: DataPath<'i>,
    /// Whether it was stopped before all tables were done.
    pub is_stopped: bool,
    /// How many tables it ran on to the end.
    pub done: Count<Item, u32>,
    /// How many made nothing, or a result that could not be kept.
    pub failed: Count<Item, u32>,
    /// How many it did not reach.
    pub not_reached: Count<Item, u32>,
    /// The tables: first those that failed, then those not reached, then the others, each in the order given.
    pub tables: MaxLen<RefVec<'i, RecipeSeriesTable<'i>>, RECIPE_SERIES_MAX>,
    /// How many tables this answer has no room for; the summary has a row for each that was reached.
    pub tables_left_out: Count<Item, u32>,
}
