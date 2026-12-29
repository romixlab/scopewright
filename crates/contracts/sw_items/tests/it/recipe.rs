//! What a recipe found, as an earlier version of the app stored it.

use sw_items::recipe::{
    RECIPE_FOUND_MAX, RECIPE_NAME_MAX, RECIPE_SETTINGS_MAX, RECIPE_VERSION_MAX, RecipeBand, RecipeBandOwned, RecipeBandPair, RecipeFigure,
    RecipeFigureOwned, RecipeLimit, RecipeLimitOwned, RecipeMark, RecipeMarkOwned, RecipeMeasure, RecipeNote, RecipeNoteOwned,
    RecipeStepDoneOwned,
};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// `RecipeStepDone` as it was at `w1.23`, before it had pairs of bands.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
struct DoneBefore<'i> {
    step: Index<Item, u16>,
    says_label: MaxLen<&'i str, RECIPE_NAME_MAX>,
    says_version: MaxLen<&'i str, RECIPE_VERSION_MAX>,
    says_settings: MaxLen<&'i str, RECIPE_SETTINGS_MAX>,
    notes: MaxLen<RefVec<'i, RecipeNote<'i>>, RECIPE_FOUND_MAX>,
    figures: MaxLen<RefVec<'i, RecipeFigure<'i>>, RECIPE_FOUND_MAX>,
    bands: MaxLen<RefVec<'i, RecipeBand<'i>>, RECIPE_FOUND_MAX>,
    marks: MaxLen<RefVec<'i, RecipeMark<'i>>, RECIPE_FOUND_MAX>,
    left_out: Count<Item, u32>,
    limits: MaxLen<RefVec<'i, RecipeLimit<'i>>, RECIPE_FOUND_MAX>,
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

fn band(name: &str) -> RecipeBandOwned {
    let one = RecipeMeasure { value: 2.0, error: Some(0.5) };
    RecipeBandOwned {
        says_name: text(name),
        says_across: text("x"),
        says_of: text("y"),
        place: one,
        width: one,
        height: one,
        area: one,
    }
}

fn before() -> DoneBeforeOwned {
    DoneBeforeOwned {
        step: Index::new(1),
        says_label: text("Fit bands"),
        says_version: text("0.37.0"),
        says_settings: text("{}"),
        notes: MaxLen::default(),
        figures: MaxLen::default(),
        bands: MaxLen::new(vec![band("Band 1"), band("Band 2")]).expect("two"),
        marks: MaxLen::default(),
        left_out: Count::new(3),
        limits: MaxLen::default(),
    }
}

#[test]
fn a_result_stored_before_there_were_pairs_opens_without_any() {
    let bytes = before().to_ww_bytes_owned().expect("encodes");
    let read = RecipeStepDoneOwned::from_ww_bytes_owned(&bytes).expect("it still opens");
    assert_eq!((read.bands, read.left_out), (before().bands, before().left_out));
    assert!(read.band_pairs.is_empty(), "nothing is known of them");
}

#[test]
fn pairs_of_bands_come_back_as_they_were_stored() {
    let bytes = before().to_ww_bytes_owned().expect("encodes");
    let mut done = RecipeStepDoneOwned::from_ww_bytes_owned(&bytes).expect("it opens");
    let pair = RecipeBandPair {
        one: Index::new(0),
        other: Index::new(1),
        area_correlation: Some(-0.25),
        height_correlation: None,
    };
    done.band_pairs = MaxLen::new(vec![pair]).expect("one");
    let bytes = done.to_ww_bytes_owned().expect("encodes");
    assert_eq!(RecipeStepDoneOwned::from_ww_bytes_owned(&bytes).expect("it opens"), done);
}
