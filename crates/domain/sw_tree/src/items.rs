//! The items of a device that a panel made from a text names, as a [Model]: which they are is known only once the text
//! is read, so their values stay as the device encoded them.

use crate::live::{Model, Plan};
use crate::typed::{Device, Value};
use crate::{Path, typed};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use wire_weaver::by_path::item_at;
use wire_weaver::call::Error;
use ww_self::{ApiItemKindOwned, PropertyAccess};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// Most values of one item kept for a drawing of its last seconds.
pub const RECENT_MAX: usize = 512;

/// The shortest time between two values of an observed property.
const EVERY: Millis<u32> = Millis::new(50);

/// How often a property that the device does not let be observed is read again.
const READ_EVERY: Millis<u32> = Millis::new(1_000);

/// What the device sent of one item.
#[derive(Debug, Default)]
struct Kept {
    recent: VecDeque<Value>,
    /// How many values came since the device was reached.
    came: Count<Item, u64>,
}

/// The last values of the items [Device::wanted] names, each under the name of the item, also where a field of it is wanted.
#[derive(Debug, Default)]
pub struct Items(BTreeMap<String, Kept>);

impl Items {
    /// The newest value of the item `name`; `None` before the first.
    pub fn newest(&self, name: &str) -> Option<&Value> {
        self.0.get(name)?.recent.back()
    }

    /// How many values of `name` came since the device was reached.
    pub fn came(&self, name: &str) -> Count<Item, u64> {
        self.0.get(name).map_or(Count::new(0), |kept| kept.came)
    }

    /// The values of `name` that came after the first `seen`, oldest first; of more than [RECENT_MAX] the newest.
    pub fn after(&self, name: &str, seen: Count<Item, u64>) -> impl Iterator<Item = &Value> {
        let kept = self.0.get(name);
        let new = kept.map_or(0, |kept| kept.came.get().saturating_sub(seen.get()));
        let skipped = kept.map_or(0, |kept| kept.recent.len().saturating_sub(usize::try_from(new).unwrap_or(usize::MAX)));
        kept.into_iter().flat_map(move |kept| kept.recent.iter().skip(skipped))
    }
}

impl Model for Items {
    const READ_EVERY: Option<Millis<u32>> = Some(READ_EVERY);

    async fn plan(device: &Device) -> Result<Plan, Error> {
        let mut plan = Plan::new();
        let mut levels: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        // two fields of one value are one item
        let wanted: BTreeSet<&str> = device.wanted().iter().map(|name| Path::split_value(name, device.bundle()).0).collect();
        for name in wanted {
            match way_of(device, name) {
                Way::Observe => {
                    let (level, item) = name.rsplit_once('.').unwrap_or(("", name));
                    levels.entry(level).or_default().push(item);
                }
                Way::Read => plan = plan.read(name),
                Way::Open => plan = plan.open(name),
                Way::Nothing => {}
            }
        }
        for (level, names) in levels {
            plan = plan.follow(level, &names, EVERY);
        }
        Ok(plan)
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        // a wanted item alone gets here, so the map holds no more than the panel names
        let kept = self.0.entry(value.name.clone()).or_default();
        if kept.recent.len() >= RECENT_MAX {
            kept.recent.pop_front();
        }
        kept.recent.push_back(value.clone());
        kept.came = Count::new(kept.came.get().saturating_add(1));
        Ok(())
    }
}

/// How the values of an item are had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Observe,
    Read,
    Open,
    /// It gives none by itself: a method, a property that is only written.
    Nothing,
}

/// How `device` gives the values of `name`. A name its API lacks is read, which tells that it is missing.
fn way_of(device: &typed::Device, name: &str) -> Way {
    let Ok(path) = Path::parse(name, device.bundle()) else {
        return Way::Read;
    };
    match item_at(device.bundle(), &path.wire()).map(|item| &item.kind) {
        Some(ApiItemKindOwned::Property { access, .. }) => match access {
            PropertyAccess::ReadOnly { observe: true } | PropertyAccess::ReadWrite { observe: true } => Way::Observe,
            PropertyAccess::WriteOnly => Way::Nothing,
            _ => Way::Read,
        },
        Some(ApiItemKindOwned::Stream { is_up: true, .. }) => Way::Open,
        Some(_) => Way::Nothing,
        None => Way::Read,
    }
}

#[cfg(test)]
mod tests {
    use super::{Items, RECENT_MAX};
    use crate::live::Model as _;
    use crate::typed::Value;
    use ww_si::Count;

    fn value(number: u32) -> Value {
        Value::of("output.voltage", None, &number).expect("a small value")
    }

    #[test]
    fn the_newest_value_and_those_not_seen_yet_are_told() {
        let mut items = Items::default();
        assert_eq!(items.newest("output.voltage"), None);
        for number in 0..3 {
            items.take(&value(number)).expect("any value is taken");
        }
        assert_eq!(items.newest("output.voltage"), Some(&value(2)));
        assert_eq!(items.came("output.voltage"), Count::new(3));
        let new: Vec<_> = items.after("output.voltage", Count::new(1)).collect();
        assert_eq!(new, [&value(1), &value(2)]);
        assert_eq!(items.after("output.current", Count::new(0)).count(), 0);
    }

    #[test]
    fn no_more_than_the_limit_is_kept() {
        let mut items = Items::default();
        let many = u32::try_from(RECENT_MAX).expect("a small limit") + 5;
        for number in 0..many {
            items.take(&value(number)).expect("any value is taken");
        }
        assert_eq!(items.after("output.voltage", Count::new(0)).count(), RECENT_MAX);
        assert_eq!(items.came("output.voltage"), Count::new(u64::from(many)));
    }
}
