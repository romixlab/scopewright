//! What a panel gives its values to.

use crate::clock::Follower;
use crate::items::{FeederId, Giver, Origin};
use crate::own::{Described, OwnKind};
use crate::track::HOLD_EVERY;
use crate::{Live, LiveItem};
use std::sync::Arc;
use sw_capture::Tick;
use sw_tree::{Change, Value};
use ww_self::ApiBundleOwned;
use ww_si::{AnyQuantityOwned, Millis, Second, Watt};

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
pub struct Feeder {
    live: Live,
    id: FeederId,
    role: String,
    every: Millis<u32>,
    device: Option<Described>,
    clock: Follower,
}

impl Feeder {
    pub(crate) fn new(live: Live, role: &str, every: Millis<u32>) -> Self {
        let id = live.items().join(role);
        Self {
            live,
            id,
            role: role.to_owned(),
            every,
            device: None,
            clock: Follower::default(),
        }
    }

    /// The device is reached, its API as it tells it: what the names of the values mean from now on.
    pub fn reached(&mut self, api: &Arc<ApiBundleOwned>) {
        if self.device.as_ref().is_none_or(|device| !Arc::ptr_eq(&device.api, api)) {
            self.device = Some(Described::new(Arc::clone(api)));
        }
    }

    /// Takes `change`, which came at `arrived` of the session's clock: a value stands at its device's time, or there where
    /// the device gives none; updates that were lost and a lost link leave a gap, in the panel's own values too. A value
    /// that cannot be kept is told by [Live::refused]. Gives whether the value tells that its device started again.
    pub fn take(&mut self, change: &Change, arrived: Tick) -> bool {
        match change {
            Change::Value(value) => return self.take_value(value, arrived),
            // the clock may have started again meanwhile
            Change::Up | Change::Resumed => self.clock = Follower::default(),
            Change::Missed(level, _) => {
                let missed = |item: &LiveItem| item.role == self.role && lies_in(&item.name, level);
                self.live.items().lose(self.id, missed, None);
            }
            Change::Disconnected | Change::Ended | Change::Failed(_) => self.live.items().gone(self.id),
            Change::Missing(..) => {}
        }
        false
    }

    fn take_value(&mut self, value: &Value, arrived: Tick) -> bool {
        let placed = value.at.as_ref().and_then(|time| self.clock.place(&value.name, time, arrived));
        let restarted = placed.is_some_and(|placed| placed.restarted);
        let Some(device) = &self.device else {
            return restarted;
        };
        let by = Giver {
            id: self.id,
            role: &self.role,
            every: self.every,
            arrived: Some(arrived),
        };
        let mut items = self.live.items();
        if restarted {
            items.lose(self.id, |_| true, None);
        }
        let at = placed.map_or(arrived, |placed| placed.at);
        items.give(by, (&value.name, Origin::Device(device)), (at, value.bytes()));
        restarted
    }

    /// All changes that came up to `now` were taken: as long as the link is up, a property the device sends after a change
    /// alone still has its last value. To be called after the changes of each frame; the readers are told each 100 ms at
    /// most. Gives after which time to call it again where nothing else draws a frame; `None` while nothing holds.
    pub fn hold(&mut self, now: Tick) -> Option<Millis<u32>> {
        let by = self.giver();
        self.live.items().hold(by, now).then_some(HOLD_EVERY)
    }

    /// Where what the device took at `time` stands on the session's clock, as [Self::take] places it; `None` before the
    /// first value with a time.
    pub fn at(&self, time: Second) -> Option<Tick> {
        self.clock.at(&time)
    }

    /// Takes `value`, which the panel made itself and calls `name`, at `at` of the session's clock. No number, such as an
    /// infinite one, is passed over, and so is one of another kind or unit than the first of its name.
    pub fn put(&mut self, name: &str, value: OwnValue, at: Tick) {
        if let Some((kind, bytes)) = OwnKind::of(value) {
            let by = self.giver();
            self.live.items().give(by, (name, Origin::Own(&kind)), (at, &bytes));
        }
    }

    /// Leaves a gap in the panel's own value `name` from `at` on: a pin that is off, a reading that failed.
    pub fn miss(&mut self, name: &str, at: Tick) {
        let missed = |item: &LiveItem| item.role == self.role && item.name == name;
        self.live.items().lose(self.id, missed, Some(at));
    }
}

impl Feeder {
    /// It as the giver of what is none of its device's values.
    fn giver(&self) -> Giver<'_> {
        Giver { id: self.id, role: &self.role, every: self.every, arrived: None }
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.live.leave(self.id);
    }
}

/// Whether the item `name` is one of the level `level` itself, or the stream of that name.
fn lies_in(name: &str, level: &str) -> bool {
    name == level || name.rsplit_once('.').map_or("", |(outer, _)| outer) == level
}

#[cfg(test)]
mod tests {
    use super::lies_in;

    #[test]
    fn a_level_has_its_own_items_alone() {
        assert!(lies_in("meter.reading", "meter"));
        assert!(lies_in("number", ""), "the root's");
        assert!(!lies_in("meter.reading", ""));
        assert!(!lies_in("gpio[1].pin[3].level", "gpio[1]"));
        assert!(!lies_in("meters.reading", "meter"));
    }
}
