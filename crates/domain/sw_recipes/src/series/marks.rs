//! The marks of a step, such as spikes: how many there are in a table, and which figures tell of a single one.

use std::collections::BTreeSet;
use sw_items::recipe::{RecipeAboutOwned, RecipeFigureOwned, RecipeStepDoneOwned};
use ww_si::units::Item;
use ww_si::{Count, Index};

/// How far the place in the name of a figure lies from that of its mark at most, as a share of it: names have six digits.
const PLACE_SHARE_MAX: f64 = 1e-5;
/// The word before the place in the name of a figure: `Height of the spike at 1580.2 mm`.
const AT: &str = "at";

/// What a step marked in a table.
#[derive(Debug, Clone)]
pub(crate) struct MarksFound {
    pub(crate) step: Index<Item, u16>,
    /// The name of the step.
    pub(crate) label: String,
    /// What the marks are: `Spike`.
    pub(crate) kinds: BTreeSet<String>,
    /// How many the step made, also those that its result has no room for.
    pub(crate) count: Count<Item, u32>,
}

impl MarksFound {
    /// The `count` marks of the step `done`.
    pub(crate) fn of(done: &RecipeStepDoneOwned, count: Count<Item, u32>) -> Self {
        Self {
            step: done.step,
            label: done.says_label.as_str().to_owned(),
            kinds: done.marks.iter().map(|mark| kind_of(mark.says_name.as_str()).to_owned()).collect(),
            count,
        }
    }
}

/// The figures of the step `done` that are of all of the table, not of a single mark.
///
/// A figure of a mark has its place in its name. No other table has a mark at just that place, so each such figure would get
/// a column with one cell.
pub(crate) fn figures_of_all(done: &RecipeStepDoneOwned) -> impl Iterator<Item = &RecipeFigureOwned> {
    let is_at_mark = |place: f64| done.marks.iter().any(|mark| (mark.from - place).abs() <= PLACE_SHARE_MAX * mark.from.abs());
    let placed = |figure: &RecipeFigureOwned| {
        if matches!(figure.about, RecipeAboutOwned::Band(_)) {
            None
        } else {
            place_in(figure.says_name.as_str())
        }
    };
    // the others of that wording are of marks that the result has no room for
    let of_marks: BTreeSet<String> = done
        .figures
        .iter()
        .filter_map(placed)
        .filter(|(_, place)| is_at_mark(*place))
        .map(|(wording, _)| wording)
        .collect();
    done.figures
        .iter()
        .filter(move |figure| placed(figure).is_none_or(|(wording, _)| !of_marks.contains(&wording)))
}

/// What a mark called `name` is: `Spike` for `Spike, height 500 V`.
fn kind_of(name: &str) -> &str {
    let is_end = |c: char| matches!(c, ',' | ':' | '(') || c.is_ascii_digit();
    name.split(is_end).next().unwrap_or(name).trim()
}

/// The place that `name` tells after the word `at`, and the wording without it; `None` where it tells none.
fn place_in(name: &str) -> Option<(String, f64)> {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    let at = words.windows(2).position(|pair| pair[0] == AT && number(pair[1]).is_some())? + 1;
    let place = number(words[at])?;
    words[at] = "";
    Some((words.join(" "), place))
}

/// The number that `word` is, but for a comma after it.
fn number(word: &str) -> Option<f64> {
    let word = word.trim_end_matches(',');
    word.contains(|c: char| c.is_ascii_digit()).then(|| word.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::{kind_of, place_in};

    #[test]
    fn a_mark_is_called_by_what_it_is() {
        for (name, kind) in [
            ("Spike, height 500 V", "Spike"),
            ("Left out of scan 2 (one)", "Left out of scan"),
            ("Edge", "Edge"),
            ("12 V", ""),
        ] {
            assert_eq!(kind_of(name), kind);
        }
    }

    #[test]
    fn a_name_tells_a_place_after_at() {
        let place = |name| place_in(name).map(|(_, place)| place);
        assert_eq!(place("Height of the spike at 1580.25 mm"), Some(1580.25));
        assert_eq!(place("Height of the spike at -3.2e-9"), Some(-3.2e-9));
        assert_eq!(place("Noise of scan 2 (one)"), None);
        assert_eq!(place("Height at the end"), None);
        let wording = |name| place_in(name).map(|(wording, _)| wording);
        assert_eq!(wording("Height at 2 mm"), wording("Height at 30 mm"));
    }
}
