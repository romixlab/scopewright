//! What a panel gives its values to.

use crate::Live;
use std::sync::Arc;
use sw_capture::Tick;
use sw_tree::Change;
use ww_self::ApiBundleOwned;
use ww_si::{AnyQuantityOwned, Millis, Watt};

/// A value a panel makes itself: no property of its device, so no track of a recording.
#[derive(Debug, Clone, PartialEq)]
pub enum OwnValue {
    /// A power, such as VBUS times the current.
    Power(Watt),
    /// The level of a pin that is read again and again: 1 high, 0 low.
    Level(bool),
    /// A quantity in its own unit, such as the average a converter's channel had since the reading before. One name keeps
    /// one unit.
    Reading(Box<AnyQuantityOwned>),
}

/// The values of one panel on their way to [Live]. Dropped, it leaves its tracks to the next feeder of the same values.
#[expect(dead_code, reason = "REC-25: the writer choice and the tracks read what the panel said")]
pub struct Feeder {
    live: Live,
    role: String,
    every: Millis<u32>,
    api: Option<Arc<ApiBundleOwned>>,
}

impl Feeder {
    pub(crate) fn new(live: Live, role: &str, every: Millis<u32>) -> Self {
        Self { live, role: role.to_owned(), every, api: None }
    }

    /// The device is reached, its API as it tells it: what the names of the values mean from now on.
    pub fn reached(&mut self, api: &Arc<ApiBundleOwned>) {
        self.api = Some(Arc::clone(api));
    }

    /// Takes `change`, which came at `arrived` of the session's clock: a value stands at its device's time, or there where
    /// the device gives none; updates that were lost and a lost link leave a gap. A value that cannot be kept is told by
    /// [Live::refused].
    pub fn take(&mut self, _change: &Change, _arrived: Tick) {
        // TODO(REC-25): the item on its track, or the gap
    }

    /// Takes `value`, which the panel made itself and calls `name`, at `at` of the session's clock.
    pub fn put(&mut self, _name: &str, _value: OwnValue, _at: Tick) {
        // TODO(REC-25): a track of the panel's own values
    }

    /// Leaves a gap in the panel's own value `name` from `at` on: a pin that is off, a reading that failed.
    pub fn miss(&mut self, _name: &str, _at: Tick) {
        // TODO(REC-25): the gap
    }
}
