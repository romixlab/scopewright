//! What the lane of a series offers under Operators beside Split channels (TL-283): the operators of one track, and those
//! of two with the other series of the project to pick from, those that count the lane's clock first. One that cannot be
//! used stays in the list, off, and says why.

use super::inputs::{Input, Why};
use super::units::Made;
use super::{KIND, Operator, series_in};
use crate::analysis;
use crate::offer::{OPERATORS, Offer};
use crate::offers::Partners;
use crate::series::{clock_of, tracks_of};
use eventfull_field::unit_symbol;
use sw_analyses_api::OperatorInfoOwned;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::Store;
use sw_producers::series::Series;

/// The id of Operators ▸ Scale and offset…, which asks for the two numbers.
pub const SCALE: &str = "operators.scale";
const ABSOLUTE: &str = "operators.absolute";
const DERIVATIVE: &str = "operators.derivative";
const INTEGRAL: &str = "operators.integral";

/// Why an operator whose track is there is off.
const MADE_ALREADY: &str = "This lane has that track already. Remove it from its own menu to make it again.";

/// An operator of two tracks in the menu.
struct Two {
    /// What the ids of its entries begin with; the second track's id in hex follows.
    prefix: &'static str,
    /// The submenu that lists the second tracks.
    menu: &'static str,
    of: fn(TrackId) -> Operator,
    /// What it makes, of this lane and the one picked.
    makes: &'static str,
}

const TWO: [Two; 4] = [
    Two {
        prefix: "operators.sum/",
        menu: "Sum with",
        of: Operator::Sum,
        makes: "the sum of this lane and that one",
    },
    Two {
        prefix: "operators.difference/",
        menu: "Difference to",
        of: Operator::Difference,
        makes: "this lane less that one",
    },
    Two {
        prefix: "operators.product/",
        menu: "Product with",
        of: Operator::Product,
        makes: "this lane times that one",
    },
    Two {
        prefix: "operators.ratio/",
        menu: "Ratio to",
        of: Operator::Ratio,
        makes: "this lane divided by that one, with a gap where that one is 0",
    },
];

/// The operator that entry `id` of a lane's menu makes a track with; `None` for another entry, [SCALE] too, whose numbers
/// the person gives.
pub fn chosen(id: &str) -> Option<Operator> {
    match id {
        ABSOLUTE => Some(Operator::Absolute),
        DERIVATIVE => Some(Operator::Derivative),
        INTEGRAL => Some(Operator::Integral),
        _ => TWO.iter().find_map(|two| {
            let second = TrackId(u64::from_str_radix(id.strip_prefix(two.prefix)?, 16).ok()?);
            Some((two.of)(second))
        }),
    }
}

/// Whether entry `id` of a lane's menu is of an operator of two tracks.
pub fn is_of_two(id: &str) -> bool {
    TWO.iter().any(|two| id.starts_with(two.prefix))
}

/// The lane whose menu it is, as the operators read it.
struct Lane<'a> {
    captures: &'a Captures,
    track: TrackId,
    known: &'a [OperatorInfoOwned],
    /// What is read, or why nothing is.
    input: Result<Input, Why>,
}

/// The entries of the operators that compute, of the lane of `track`, given the session's operators `known`; those of
/// two tracks as `partners` says.
pub(super) fn entries(captures: &Captures, (track, partners): (TrackId, Partners), known: &[OperatorInfoOwned]) -> Vec<Offer> {
    let store = captures.store();
    let input = series_in(store, track).ok_or(Why::NoSeries).and_then(|(at, _)| Input::of(store, at));
    let lane = Lane { captures, track, known, input };
    let mut entries = lane.of_one();
    if partners == Partners::Listed {
        entries.extend(lane.of_two());
    }
    entries
}

impl Lane<'_> {
    /// The operators of this lane alone.
    fn of_one(&self) -> Vec<Offer> {
        let entry = |(id, label): (&str, &str), operator: Operator, hover: &dyn Fn(&str) -> String| {
            let made = self.input.as_ref().ok().and_then(|input| input.made(operator, None).ok());
            Offer {
                id: id.to_owned(),
                label: label.to_owned(),
                hover: hover(&made.as_ref().map(unit_words).unwrap_or_default()),
                off: self.off(operator),
                menu: vec![OPERATORS.to_owned()],
                checked: None,
            }
        };
        // its numbers are not known yet, and NaN is the same as none a track was made with
        let scaled = Operator::Scale { factor: f64::NAN, offset: f64::NAN };
        vec![
            entry((SCALE, "Scale and offset..."), scaled, &|unit| {
                format!("Asks for a factor and an offset, and makes a track of this lane times the factor and the offset more{unit}.")
            }),
            entry((ABSOLUTE, "Absolute value"), Operator::Absolute, &|unit| {
                format!("Makes a track of this lane's values without their sign{unit}.")
            }),
            entry((DERIVATIVE, "Derivative"), Operator::Derivative, &|unit| {
                format!("Makes a track of this lane's change per second, from each sample to the next{unit}. It starts anew after a gap.")
            }),
            entry((INTEGRAL, "Integral"), Operator::Integral, &|unit| {
                format!("Makes a track of the area under this lane over time{unit}. It starts at 0, and at 0 anew after each gap.")
            }),
        ]
    }

    /// Why this lane takes no `operator` of itself alone now; `None` where it does.
    fn off(&self, operator: Operator) -> Option<String> {
        let input = match &self.input {
            Ok(input) => input,
            Err(why) => return Some(why.words()),
        };
        let needs_time = matches!(operator, Operator::Derivative | Operator::Integral);
        if needs_time && Series::of(self.captures.store(), (input.at.run, input.at.track)).is_none_or(|series| series.rate.is_none()) {
            return Some("Its clock counts no time.".to_owned());
        }
        self.has(operator).then(|| MADE_ALREADY.to_owned())
    }

    /// Whether the track of `operator` is there over every run of the lane.
    fn has(&self, operator: Operator) -> bool {
        let does = |part: &&OperatorInfoOwned| part.input.track == self.track && part.span.is_none() && part.settings.operator == operator;
        let parts: Vec<_> = self.known.iter().filter(does).collect();
        let runs = analysis::lane::runs(&KIND, self.captures.store(), self.track);
        !parts.is_empty() && runs.iter().all(|run| parts.iter().any(|part| part.input.run == *run))
    }

    /// The operators of this lane and another: each with every other series of the project.
    fn of_two(&self) -> Vec<Offer> {
        let others = self.others();
        TWO.iter().flat_map(|two| self.with_each(two, &others)).collect()
    }

    /// The entries of `two`, one per track of `others`; one entry, off, where there is none.
    fn with_each(&self, two: &Two, others: &[Other]) -> Vec<Offer> {
        let entry = |id: String, label: String, (hover, off): (String, Option<String>)| Offer {
            id,
            label,
            hover,
            off,
            menu: vec![OPERATORS.to_owned(), two.menu.to_owned()],
            checked: None,
        };
        let first = match &self.input {
            Ok(first) => first,
            Err(why) => {
                let hover = format!("Makes a track of {}.", two.makes);
                let off = entry(two.prefix.to_owned(), two.menu.to_owned(), (hover, Some(why.words())));
                return vec![Offer { menu: vec![OPERATORS.to_owned()], ..off }];
            }
        };
        if others.is_empty() {
            let off = "This project has no other series of numbers: record or open one, or split a lane of several channels.";
            return vec![entry(
                two.prefix.to_owned(),
                "No other series".to_owned(),
                (String::new(), Some(off.to_owned())),
            )];
        }
        let of_other = |other: &Other| {
            let operator = (two.of)(other.track);
            let made = other
                .input
                .as_ref()
                .map_err(Why::words)
                .and_then(|second| first.made(operator, Some(second)).map_err(|why| why.words()));
            let unit = made.as_ref().map(unit_words).unwrap_or_default();
            let hover = format!(
                "Makes a track of {}{unit}. That one is read at this lane's times, straight between its samples; where it has a gap \
                 or does not reach, so does the result.",
                two.makes
            );
            let off = made.err().or_else(|| self.has(operator).then(|| MADE_ALREADY.to_owned()));
            entry(format!("{}{:016x}", two.prefix, other.track.0), other.name.clone(), (hover, off))
        };
        others.iter().map(of_other).collect()
    }

    /// The other series of the project, those that count this lane's clock first, each group by name.
    fn others(&self) -> Vec<Other> {
        let store = self.captures.store();
        let Ok(first) = &self.input else { return Vec::new() };
        let clock = clock_of(store, first.at);
        let tracks = tracks_of(store).into_iter().filter(|track| *track != self.track);
        let mut others: Vec<Other> = tracks
            .filter_map(|track| {
                let (at, _) = series_in(store, track)?;
                let is_far = !any_run(store, track, |at| clock_of(store, at) == clock);
                let name = self.captures.lane_name(at.track).unwrap_or_else(|| format!("track {:016x}", track.0));
                let input = first.with(store, track, None);
                Some(Other { track, name, is_far, input })
            })
            .collect();
        others.sort_by(|a, b| (a.is_far, &a.name, a.track).cmp(&(b.is_far, &b.name, b.track)));
        others
    }
}

/// Whether `is_so` holds for a run on the lane of `track`.
fn any_run(store: &Store, track: TrackId, is_so: impl Fn(TrackRef) -> bool) -> bool {
    analysis::runs_over(store, track).into_iter().any(|run| is_so(TrackRef { run, track }))
}

/// A series a lane's operator may take as its second.
struct Other {
    track: TrackId,
    /// The name on its lane.
    name: String,
    /// It counts another clock than the lane.
    is_far: bool,
    /// What is read, or why it is not.
    input: Result<Input, Why>,
}

/// The unit of what is `made`, as an entry says it: ", in W"; nothing for plain numbers.
fn unit_words(made: &Made) -> String {
    made.unit.as_ref().map(|unit| format!(", in {}", unit_symbol(unit))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_of_an_entry_names_its_operator_and_its_second_track() {
        let second = TrackId(0xfeed_0000_0000_0001);
        let of = |two: &Two| chosen(&format!("{}{:016x}", two.prefix, second.0));
        let all: Vec<_> = TWO.iter().filter_map(of).collect();
        let expected = [
            Operator::Sum(second),
            Operator::Difference(second),
            Operator::Product(second),
            Operator::Ratio(second),
        ];
        assert_eq!(all, expected);
        assert_eq!(chosen(INTEGRAL), Some(Operator::Integral));
        assert_eq!(chosen(SCALE), None, "its numbers are asked for first");
        assert_eq!(chosen(super::super::SPLIT), None);
        assert_eq!(chosen("operators.sum/"), None, "the entry of no track");
    }
}
