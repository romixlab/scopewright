//! Why the settings are not sent, and the field that is to be changed.

use crate::draft::Draft;
use sw_logic::check::{ConfigFault, check};
use ww_logic_analyzer::LaCapabilitiesOwned;

/// A field of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Field {
    Channels,
    Trigger,
    Rate,
    Depth,
    Before,
    Threshold,
}

/// Why a capture is not asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// Where it shows.
    pub(crate) field: Field,
    pub(crate) why: String,
}

impl Refusal {
    pub(crate) fn new(field: Field, why: impl Into<String>) -> Self {
        Self { field, why: why.into() }
    }

    /// Why `draft` does not fit what the analyzer `can` do; `None` when it does.
    pub(crate) fn of(draft: &Draft, can: &LaCapabilitiesOwned) -> Option<Self> {
        let config = match draft.capture() {
            Ok(config) => config,
            Err(why) => return Some(Self::new(Field::Channels, why)),
        };
        if let Err(fault) = check(&config, can) {
            return Some(Self::new(field_of(&fault), fault.to_string()));
        }
        let threshold = config.threshold?;
        let outside = draft.ticked().filter_map(|line| {
            let info = can.channels.get(usize::from(line.channel.get()))?;
            let range = info.threshold?;
            let is_within = range.min <= threshold && threshold <= range.max;
            (!is_within).then(|| format!("{} takes {:#} to {:#}", info.name.as_str(), range.min, range.max))
        });
        outside.map(|why| Self::new(Field::Threshold, why)).next()
    }
}

/// The field `fault` is about.
fn field_of(fault: &ConfigFault) -> Field {
    match fault {
        ConfigFault::NoChannel | ConfigFault::UnknownChannel { .. } | ConfigFault::Twice { .. } => Field::Channels,
        // no rate takes so many channels
        ConfigFault::TooFast { rate_max: None, .. } => Field::Channels,
        ConfigFault::NoRate | ConfigFault::TooFast { .. } => Field::Rate,
        ConfigFault::NoSamples | ConfigFault::TooManyLevels { .. } => Field::Depth,
        ConfigFault::PreTrigger => Field::Before,
        ConfigFault::NoTrigger
        | ConfigFault::Stages { .. }
        | ConfigFault::Conditions { .. }
        | ConfigFault::NotCaptured { .. }
        | ConfigFault::NoTriggerOut => Field::Trigger,
        ConfigFault::NoThreshold => Field::Threshold,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::tests::{analyzer, draft};
    use crate::draft::{Threshold, When};
    use ww_si::{Count, Index};

    /// The field that refuses the draft of `channels` once `change` was made.
    fn refused(channels: &[u8], change: impl FnOnce(&mut Draft)) -> Option<Field> {
        let mut draft = draft(channels);
        change(&mut draft);
        Refusal::of(&draft, &analyzer()).map(|refusal| refusal.field)
    }

    #[test]
    fn each_refusal_shows_at_its_field() {
        assert_eq!(refused(&[0, 1], |_| ()), None);
        assert_eq!(refused(&[], |_| ()), Some(Field::Channels));
        assert_eq!(refused(&[0, 1, 2, 3, 4], |_| ()), Some(Field::Rate), "five channels at 100 MHz");
        assert_eq!(refused(&[0], |draft| draft.samples = Count::new(0)), Some(Field::Depth));
        assert_eq!(refused(&[0, 1], |draft| draft.samples = Count::new(1 << 30)), Some(Field::Depth), "too many levels");
        let late = |draft: &mut Draft| {
            draft.wait_for(Index::new(0), When::Rises);
            draft.before = Count::new(10_001);
        };
        assert_eq!(refused(&[0], late), Some(Field::Before));
        let three = |draft: &mut Draft| (0..3).for_each(|channel| draft.wait_for(Index::new(channel), When::High));
        assert_eq!(refused(&[0, 1, 2], three), Some(Field::Trigger), "it takes two conditions");
    }

    #[test]
    fn a_threshold_has_to_fit_the_channels_that_have_one() {
        let set = |millivolts| move |draft: &mut Draft| draft.threshold = Some(Threshold::new(millivolts));
        assert_eq!(refused(&[0], set(1_000)), Some(Field::Threshold), "channel 0 has none");
        assert_eq!(refused(&[0, 5], set(1_000)), None);
        assert_eq!(refused(&[0, 5], set(2_001)), Some(Field::Threshold));
    }

    #[test]
    fn an_edge_is_refused_where_the_analyzer_sees_none() {
        let mut can = analyzer();
        can.trigger.edges = false;
        let mut draft = draft(&[0]);
        draft.wait_for(Index::new(0), When::Edge);
        assert_eq!(Refusal::of(&draft, &can).map(|refusal| refusal.field), Some(Field::Trigger));
    }
}
