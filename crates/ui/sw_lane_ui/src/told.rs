//! What the commands are told of a lane, and whether that changed since the last frame.

use crate::words;
use eventfull_timeline::small::{Extremes, LanePoint, LaneState};
use std::borrow::Cow;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TileNumber};
use sw_api::sw_layouts_api::{PanelLaneExtremes, PanelLaneLook, PanelLaneValue};
use sw_commands::PanelLaneTold;
use sw_live::LiveItem;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What a lane shows in this frame, borrowed: a frame like the one before makes nothing of it.
pub(crate) struct Now<'a> {
    pub(crate) tile: TileNumber,
    pub(crate) name: &'a str,
    pub(crate) item: &'a LiveItem,
    pub(crate) field: Option<&'a str>,
    pub(crate) look: PanelLaneLook,
    pub(crate) state: &'a LaneState,
    pub(crate) newest: Option<&'a LanePoint>,
    pub(crate) extremes: Option<&'a Extremes>,
}

impl Now<'_> {
    /// Whether `told` says the same.
    pub(crate) fn is(&self, told: &PanelLaneTold) -> bool {
        let is_same_lane = told.tile == self.tile
            && same(&told.name, self.name)
            && same(&told.source.role.0, &self.item.role)
            && same(&told.source.path, &self.item.name)
            && is_same(told.field.as_ref(), self.field);
        is_same_lane
            && told.look == self.look
            && told.newest == self.value()
            && told.extremes == self.reach()
            && is_same(told.unit.as_ref(), self.unit())
            && same(&told.state, &self.standing())
    }

    /// What the commands are told.
    pub(crate) fn owned(&self) -> PanelLaneTold {
        PanelLaneTold {
            tile: self.tile,
            name: cut(self.name),
            source: SourceRefOwned {
                role: RoleOwned(cut(&self.item.role)),
                path: cut(&self.item.name),
            },
            field: self.field.map(cut),
            unit: self.unit().map(cut),
            look: self.look,
            state: cut(&self.standing()),
            newest: self.value(),
            extremes: self.reach(),
        }
    }

    fn standing(&self) -> Cow<'_, str> {
        words::standing(self.state, self.field)
    }

    /// The newest value; `None` for one that is no number.
    fn value(&self) -> Option<PanelLaneValue> {
        let newest = self.newest?;
        let value = newest.value.filter(|value| value.is_finite())?;
        Some(PanelLaneValue { at: SessionTime::new(Nanos::new(newest.tick.0)), value })
    }

    fn reach(&self) -> Option<PanelLaneExtremes> {
        let &Extremes { lowest, highest, .. } = self.extremes?;
        let is_known = lowest.is_finite() && highest.is_finite();
        is_known.then_some(PanelLaneExtremes { lowest, highest })
    }

    fn unit(&self) -> Option<&str> {
        self.newest.filter(|newest| newest.value.is_some()).and_then(|newest| unit_of(&newest.text))
    }
}

/// The unit in a value as a lane writes it, `A` in `0.482 A`; `None` for a number without one.
fn unit_of(text: &str) -> Option<&str> {
    let (_, unit) = text.rsplit_once([' ', '\u{a0}', '\u{202f}'])?;
    let is_number = unit.starts_with(|first: char| first.is_ascii_digit());
    (!unit.is_empty() && !is_number).then_some(unit)
}

/// The start of `text` that a field of at most `max` bytes holds.
// spirit-level: allow(exact-units-plain-number) the length of a text, in bytes
fn start(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default()
}

fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(start(text, MAX).to_owned()).expect("cut to the most it holds")
}

fn same<const MAX: usize>(told: &MaxLen<String, MAX>, text: &str) -> bool {
    told.as_str() == start(text, MAX)
}

fn is_same<const MAX: usize>(told: Option<&MaxLen<String, MAX>>, text: Option<&str>) -> bool {
    match (told, text) {
        (Some(told), Some(text)) => same(told, text),
        (told, text) => told.is_none() && text.is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Now, unit_of};
    use eventfull_timeline::small::{Extremes, LanePoint, LaneState};
    use sw_api::sw_api_types::TileNumber;
    use sw_api::sw_layouts_api::{PANEL_LANE_NAME_MAX, PanelLaneLook, PanelLaneScale};
    use sw_capture::Tick;
    use sw_live::LiveItem;
    use ww_si::Millis;

    fn item() -> LiveItem {
        LiveItem { role: "pw0".to_owned(), name: "meter.reading".to_owned() }
    }

    fn point(tick: i64, value: f64) -> LanePoint {
        LanePoint { tick: Tick(tick), value: Some(value), text: format!("{value} A") }
    }

    fn now<'a>(name: &'a str, item: &'a LiveItem, newest: &'a LanePoint) -> Now<'a> {
        Now {
            tile: TileNumber(3),
            name,
            item,
            field: Some("current"),
            look: PanelLaneLook { span: Millis::new(8_000), scale: PanelLaneScale::FromZero },
            state: &LaneState::Live,
            newest: Some(newest),
            extremes: None,
        }
    }

    #[test]
    fn what_was_told_is_told_again_only_when_it_changed() {
        let (item, first, second) = (item(), point(10, 0.5), point(20, 0.5));
        let told = now("Current", &item, &first).owned();
        assert_eq!((told.unit.as_ref().map(|unit| unit.as_str()), told.state.as_str()), (Some("A"), "live"));
        assert!(now("Current", &item, &first).is(&told));
        assert!(!now("Current", &item, &second).is(&told), "the same value at a later time");
        assert!(!now("VBUS", &item, &first).is(&told));
        let quiet = Now { state: &LaneState::Quiet, ..now("Current", &item, &first) };
        assert!(!quiet.is(&told));
        let extremes = Extremes { lowest: 0.1, highest: 0.5, text: "0.1 to 0.5 A".to_owned() };
        let reaching = Now { extremes: Some(&extremes), ..now("Current", &item, &first) };
        assert!(!reaching.is(&told));
    }

    #[test]
    fn a_long_name_is_cut_between_characters_and_stays_the_same() {
        let (item, newest) = (item(), point(10, 0.5));
        let long = "é".repeat(PANEL_LANE_NAME_MAX);
        let told = now(&long, &item, &newest).owned();
        assert_eq!(told.name.len(), PANEL_LANE_NAME_MAX);
        assert!(now(&long, &item, &newest).is(&told));
    }

    #[test]
    fn a_value_that_is_no_number_is_not_told() {
        let (item, newest) = (item(), point(10, f64::NAN));
        let told = now("Current", &item, &newest).owned();
        assert_eq!(told.newest, None);
    }

    #[test]
    fn the_unit_is_what_follows_the_number() {
        assert_eq!(["0.482 A", "-3 mA", "12", "1 000", "7 "].map(unit_of), [Some("A"), Some("mA"), None, None, None]);
    }
}
