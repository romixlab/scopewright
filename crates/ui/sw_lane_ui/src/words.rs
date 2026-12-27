//! What a lane says, beside the words the widget has of its own.

use eventfull_timeline::small::LaneState;
use std::borrow::Cow;
use ww_si::Millis;

/// Before the first value.
pub(crate) const NOT_READ: &str = "Not read from the device yet";
/// Why a moment cannot be shown on the timeline.
pub(crate) const NOT_RECORDED: &str = "Not recorded. Record this input, then a click shows it on the timeline.";
/// Why a span is longer than what the app keeps.
pub(crate) const TOO_LONG: &str = "The app keeps live values for about 2 min. Record them to see more.";
/// The title of the notice when a moment could not be shown.
pub(crate) const NOT_SHOWN: &str = "Not shown on the timeline";
/// How the commands are told of a lane that shows values up to now.
const LIVE: &str = "live";
/// How the commands are told of a lane whose newest value is old.
const QUIET: &str = "no new values";

/// Why a lane cannot show the last `span`; `None` when it can.
pub(crate) fn why_not_span(span: Millis<u32>) -> Option<&'static str> {
    (span > sw_live::SPAN_MAX).then_some(TOO_LONG)
}

/// How a lane of the number `field` stands, for the commands: "live", or why it shows nothing.
pub(crate) fn standing<'a>(state: &'a LaneState, field: Option<&str>) -> Cow<'a, str> {
    match (state, field) {
        (LaneState::Live, _) => LIVE.into(),
        (LaneState::Quiet, _) => QUIET.into(),
        (LaneState::Waiting, _) => NOT_READ.into(),
        (LaneState::NoField, field) => format!("This firmware's reading has no field `{}`.", field.unwrap_or_default()).into(),
        (LaneState::NotANumber, Some(field)) => format!("`{field}` is not a number: it has no graph.").into(),
        (LaneState::NotANumber, None) => "The value is not a number: it has no graph.".into(),
        (LaneState::Refused(why) | LaneState::Failed(why), _) => why.as_str().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{NOT_READ, TOO_LONG, standing, why_not_span};
    use crate::SPANS;
    use eventfull_timeline::small::LaneState;
    use ww_si::Millis;

    #[test]
    fn every_span_offered_can_be_kept_and_a_longer_one_says_why_not() {
        assert_eq!(SPANS.map(why_not_span), [None; 3]);
        assert_eq!(why_not_span(Millis::new(120_001)), Some(TOO_LONG));
    }

    #[test]
    fn each_state_has_its_words() {
        let of = |state: LaneState| standing(&state, Some("mode")).into_owned();
        assert_eq!(of(LaneState::Live), "live");
        assert_eq!(of(LaneState::Quiet), "no new values");
        assert_eq!(of(LaneState::Waiting), NOT_READ);
        assert_eq!(of(LaneState::NoField), "This firmware's reading has no field `mode`.");
        assert_eq!(of(LaneState::NotANumber), "`mode` is not a number: it has no graph.");
        assert_eq!(standing(&LaneState::NotANumber, None), "The value is not a number: it has no graph.");
        assert_eq!(of(LaneState::Refused("Off.".to_owned())), "Off.");
        assert_eq!(of(LaneState::Failed("The file is cut.".to_owned())), "The file is cut.");
    }
}
