//! A burst of a lane of groups as a person and an agent read it (TL-388): its group, its decay and its ring. Its class is
//! the number of its group, so a lane, a table and a chart colour the bursts by group; 0 is a burst in none.

use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind, meaning};
use sw_items::burst_group::{GROUPED_BURST_PATH, GroupedBurst, NoDecayWhy};
use ww_api::shrink_wrap::DeserializeShrinkWrap as _;

/// The unit of an energy: the square at full scale 1 times seconds.
const ENERGY_UNIT: &str = eventfull_view::decode::BURST_ENERGY_UNIT;

/// Every field a grouped burst can have; one it lacks, such as the decay of a burst that does not decay, is not told.
const FIELDS: &[FieldDef] = &[
    FieldDef::integer("group", ""),
    FieldDef::number("distance", ""),
    FieldDef::number("length", "s"),
    FieldDef::number("peak", ""),
    FieldDef::number("rise", "s"),
    FieldDef::number("energy", ENERGY_UNIT),
    FieldDef::number("decay", "s"),
    FieldDef::number("decay error", "s"),
    FieldDef::number("second decay", "s"),
    FieldDef::number("second decay error", "s"),
    FieldDef::number("fit quality", ""),
    FieldDef::number("frequency", "Hz"),
    FieldDef::number("spacing", "s"),
    FieldDef::text("no decay"),
];

/// What each field measures.
const MEANINGS: &[(&str, &str)] = &[
    ("group", "The group of bursts that are alike, 1 the largest. A burst like no others has none."),
    ("distance", "How far the burst lies from the middle of its group, 1 the usual distance there."),
    ("length", "From the start of the burst to its end."),
    (
        "peak",
        "The largest distance of a sample from the level before the burst, as a share of full scale.",
    ),
    ("rise", "From the start of the burst to its peak."),
    ("energy", "The square of the signal's distance from that level, summed over the burst's time."),
    (
        "decay",
        "The time in which the envelope falls to 1/e after the peak. With two exponentials, the shorter one.",
    ),
    ("decay error", "The standard error of the decay time, from how the envelope scatters about the fit."),
    ("second decay", "The longer decay time of an envelope that has two."),
    ("second decay error", "The standard error of the second decay time."),
    ("fit quality", "The share of the envelope's variance the fitted decay explains, 1 for all of it."),
    ("frequency", "The frequency the burst rings at after its peak."),
    (
        "spacing",
        "From the start of the burst before to the start of this one; for the first, to the next.",
    ),
    ("no decay", "Why the burst has no decay time."),
];

/// Tells a [GroupedBurst] in shrink_wrap bytes, as a lane of grouped bursts stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroupedBurstDescriber;

/// The digits of a measured value.
const DIGITS: Decimals = Decimals::significant(3);

/// Why a burst has no decay, in words.
const fn why_words(why: NoDecayWhy) -> &'static str {
    match why {
        NoDecayWhy::Silent => "it does not stand out",
        NoDecayWhy::Short => "too short after its peak",
        NoDecayWhy::Steady => "it stays or grows",
        NoDecayWhy::Irregular => "it falls in no exponential",
        NoDecayWhy::Missing => "samples are missing",
        NoDecayWhy::Long => "too long to read",
        NoDecayWhy::Unknown(_) => "for a reason of a newer Scopewright",
    }
}

/// The measured values of `burst` after its group: name, value, unit.
fn measured(burst: &GroupedBurst) -> [(&'static str, Option<f32>, &'static str); 12] {
    [
        ("distance", burst.distance.map(|value| value.get()), ""),
        ("length", Some(burst.length.get()), "s"),
        ("peak", Some(burst.peak.get()), ""),
        ("rise", Some(burst.rise.get()), "s"),
        ("energy", Some(burst.energy.get()), ENERGY_UNIT),
        ("decay", burst.decay.map(|value| value.get()), "s"),
        ("decay error", burst.decay_error.map(|value| value.get()), "s"),
        ("second decay", burst.second_decay.map(|value| value.get()), "s"),
        ("second decay error", burst.second_decay_error.map(|value| value.get()), "s"),
        ("fit quality", burst.quality.map(|value| value.get()), ""),
        ("frequency", burst.frequency.map(|value| value.get()), "Hz"),
        ("spacing", burst.spacing.map(|value| value.get()), "s"),
    ]
}

/// The value `value` in `unit`, in the words of a row.
fn said(value: f32, unit: &'static str, digits: u8) -> String {
    let mut words = Description::default();
    let value = FieldValue::Number { value: f64::from(value), unit: unit.into() };
    let row = words.number("", &value, Decimals::significant(digits));
    format!("{} {}", row.text, row.unit)
}

impl Describe for GroupedBurstDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: sw_items::ITEMS_CRATE, path: GROUPED_BURST_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "bursts in groups",
            hover: "Each burst with its decay and the group of bursts it is like, coloured by group.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, digits: u8) -> Option<Description> {
        let burst = GroupedBurst::from_ww_bytes(payload).ok()?;
        let group = burst.group.map(|group| group.get());
        let short = group.map_or_else(|| "no group".to_owned(), |group| format!("group {group}"));
        let decay = burst
            .decay
            .map_or_else(|| "no decay".to_owned(), |decay| format!("decay {}", said(decay.get(), "s", digits)));
        let told = Description::new(format!("{short}, {decay}"), short.clone(), group.unwrap_or(0));
        let mut told = told.titled(format!("burst, {short}")).like(short);
        if let Some(group) = group {
            told.row("group", group.to_string()).mark().in_title();
            told.field("group", FieldValue::Integer { value: i64::from(group), unit: "".into() });
        }
        for (name, value, unit) in measured(&burst) {
            let Some(value) = value else { continue };
            let value = FieldValue::Number { value: f64::from(value), unit: unit.into() };
            let row = told.measured(name, value, DIGITS);
            if matches!(name, "decay" | "frequency" | "length") {
                row.main();
            }
        }
        if let Some(why) = burst.no_decay {
            told.row("no decay", why_words(why).to_owned()).main();
            told.field("no decay", FieldValue::Text(why_words(why).to_owned()));
        }
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        meaning(MEANINGS, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::{Fixed, IndexFrom1};
    use ww_api::shrink_wrap::SerializeShrinkWrap as _;

    fn burst() -> GroupedBurst {
        GroupedBurst {
            length: Fixed::try_new(0.2).expect("a number"),
            peak: Fixed::try_new(0.25).expect("a number"),
            rise: Fixed::try_new(0.001).expect("a number"),
            energy: Fixed::try_new(0.000_5).expect("a number"),
            decay: Fixed::try_new(0.03).ok(),
            decay_error: Fixed::try_new(0.000_2).ok(),
            second_decay: Fixed::try_new(0.09).ok(),
            second_decay_error: Fixed::try_new(0.001).ok(),
            quality: Fixed::try_new(0.99).ok(),
            no_decay: None,
            frequency: Fixed::try_new(440.0).ok(),
            spacing: Fixed::try_new(1.5).ok(),
            group: IndexFrom1::try_new(2).ok(),
            distance: Fixed::try_new(0.8).ok(),
        }
    }

    fn told(burst: &GroupedBurst) -> Description {
        let mut buf = [0_u8; 128];
        let payload = burst.to_ww_bytes(&mut buf).expect("it encodes");
        GroupedBurstDescriber.describe(payload, 0, 3).expect("a grouped burst")
    }

    fn lone() -> GroupedBurst {
        GroupedBurst {
            decay: None,
            decay_error: None,
            second_decay: None,
            second_decay_error: None,
            quality: None,
            no_decay: Some(NoDecayWhy::Steady),
            group: None,
            distance: None,
            ..burst()
        }
    }

    #[test]
    fn a_burst_is_classed_and_named_by_its_group() {
        let in_two = told(&burst());
        assert_eq!((in_two.class, in_two.short.as_str()), (2, "group 2"));
        assert!(in_two.line.starts_with("group 2, decay 30"), "{}", in_two.line);
        let in_none = told(&lone());
        assert_eq!((in_none.class, in_none.line.as_str()), (0, "no group, no decay"));
        assert!(
            GroupedBurstDescriber.describe(&[0xff], 0, 3).is_none(),
            "a payload that is no burst is told as none"
        );
    }

    #[test]
    fn what_a_burst_lacks_is_not_told() {
        let lone = told(&lone());
        let names: Vec<_> = lone.fields().iter().map(|field| &*field.name).collect();
        assert_eq!(names, ["length", "peak", "rise", "energy", "frequency", "spacing", "no decay"]);
    }

    #[test]
    fn every_field_told_is_declared_and_says_what_it_measures() {
        for told in [told(&burst()), told(&lone())] {
            assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
        }
        assert!(FIELDS.iter().all(|def| GroupedBurstDescriber.about(def.name).is_some()));
    }
}
