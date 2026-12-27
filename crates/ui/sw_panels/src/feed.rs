//! What a panel follows of its device, given to the live values its small lanes draw (REC-25).
//!
//! [DevicePanel](crate::DevicePanel) has a [LiveFeed], and so has a widget that follows devices on its own, such as the
//! farm. It gets each change before the model does. When the live values cannot be kept it gives nothing, and the lanes
//! say why.

use crate::LaneHost;
use logweaver_marks::Text;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use sw_commands::{Commands, Tick};
use sw_live::{Feeder, Live};
use sw_tree::live::{Change, Model, Plan};
use sw_tree::typed::Device;
use ww_si::{Millis, Second};

/// The time between two values of a plan that asks for none: it follows no property and reads nothing again.
const EVERY_DEFAULT: Millis<u32> = Millis::new(1_000);
/// How much older than the newest value one may be and still belong to the same run of the device: the samples of a
/// batch come a little after a single value taken later.
const LATE_MAX: Millis<u32> = Millis::new(1_000);

/// The shortest time between two values that an observation asks for, told by its plan as it opens.
#[derive(Debug, Clone, Default)]
pub struct PlanPace(Arc<OnceLock<Millis<u32>>>);

impl PlanPace {
    /// What [changes_planned](sw_tree::live::changes_planned) tells the plan of `M`. An observation opened anew has the
    /// same plan, so the first one stays.
    pub fn told<M: Model>(&self) -> impl FnOnce(&Plan) + Send + 'static + use<M> {
        let pace = Arc::clone(&self.0);
        move |plan| {
            let every = [plan.every(), M::READ_EVERY].into_iter().flatten().min();
            pace.get_or_init(|| every.unwrap_or(EVERY_DEFAULT));
        }
    }
}

/// A feeder, and what it was made for.
struct Fed {
    live: Live,
    every: Millis<u32>,
    feeder: Mutex<Feeder>,
}

/// The way of one panel's values to the live values of the shown project.
pub struct LiveFeed {
    commands: Commands,
    role: String,
    device: Option<Device>,
    pace: PlanPace,
    fed: Option<Fed>,
    /// The newest time the device gave, on its own clock.
    newest: Option<Second>,
}

impl LiveFeed {
    /// For what follows the device under `role`. Nothing is given before [Self::opens] and [Self::reached].
    pub fn new(lanes: &LaneHost, role: &str) -> Self {
        Self {
            commands: lanes.commands().clone(),
            role: role.to_owned(),
            device: None,
            pace: PlanPace::default(),
            fed: None,
            newest: None,
        }
    }

    /// The role of the device.
    pub fn role(&self) -> &str {
        &self.role
    }

    /// An observation is opened: what its plan has to tell its pace to. Values go on at the pace before until then.
    pub fn opens(&mut self) -> PlanPace {
        self.pace = PlanPace::default();
        self.pace.clone()
    }

    /// The device is reached: what the names of its values mean from now on.
    pub fn reached(&mut self, device: &Device) {
        if let Some(fed) = &mut self.fed {
            unpoisoned(fed.feeder.get_mut()).reached(device.bundle());
        }
        self.device = Some(device.clone());
    }

    /// Takes `changes`, which came just now, in their order.
    pub fn take<'a>(&mut self, changes: impl IntoIterator<Item = &'a Change>) {
        let mut changes = changes.into_iter().peekable();
        if changes.peek().is_none() {
            return;
        }
        self.renew();
        let arrived = Tick(self.commands.now().raw());
        for change in changes {
            self.look_back(change);
            if let Some(fed) = &mut self.fed {
                unpoisoned(fed.feeder.get_mut()).take(change, arrived);
            }
        }
    }

    /// After the changes of a frame, how the observation stands: opened anew as `lost` changes found no room in its queue,
    /// or `is_over`. Either leaves a gap until the next values. Otherwise the values that came last hold up to now; gives
    /// after which time to draw the next frame at the latest, so that they go on holding.
    pub fn stands(&mut self, lost: Option<u64>, is_over: bool) -> Option<Millis<u32>> {
        if let Some(lost) = lost {
            self.reopened(lost);
            return None;
        }
        if is_over {
            self.left();
            return None;
        }
        let now = Tick(self.commands.now().raw());
        let fed = self.fed.as_mut()?;
        unpoisoned(fed.feeder.get_mut()).hold(now)
    }

    fn reopened(&mut self, lost: u64) {
        logweaver_marks::warn!(
            name: "live.reopened",
            "{role} is observed anew: {lost} changes found no room in the queue",
            role: str = Text::format(format_args!("{}", self.role)).as_str(),
            lost: u64 = lost
        );
        self.take([&Change::Disconnected]);
    }

    /// Nothing follows the device any more: a gap until something does.
    pub fn left(&mut self) {
        self.take([&Change::Ended]);
    }

    /// What takes the values a panel makes itself; `None` while the live values cannot be kept or nothing came yet. The
    /// guard is not to be held while a lane is shown.
    pub fn feeder(&self) -> Option<MutexGuard<'_, Feeder>> {
        self.fed.as_ref().map(|fed| unpoisoned(fed.feeder.lock()))
    }

    /// Makes the feeder anew where the pace changed or the window shows another project. The one before goes only after
    /// the new one is there, so the tracks of the role are never without one.
    fn renew(&mut self) {
        let (Some(device), Some(&every)) = (&self.device, self.pace.0.get()) else {
            return;
        };
        // the lanes ask for the same store and say why there is none
        let Ok(live) = self.commands.live() else {
            self.fed = None;
            return;
        };
        let store = live.captures().session();
        if self.fed.as_ref().is_some_and(|fed| fed.every == every && fed.live.captures().session() == store) {
            return;
        }
        let mut feeder = live.follow(&self.role, every);
        feeder.reached(device.bundle());
        self.fed = Some(Fed { live, every, feeder: Mutex::new(feeder) });
    }

    /// Logs a time of the device that lies before what it gave already: its clock started again.
    fn look_back(&mut self, change: &Change) {
        let Change::Value(value) = change else { return };
        let Some(at) = value.at else { return };
        let back = self.newest.map_or(0.0, |newest| newest.to_f64() - at.to_f64());
        if back > Second::from(LATE_MAX).to_f64() {
            logweaver_marks::info!(
                name: "live.went_back",
                "{role} gave a time {back_ms} ms before its newest: its clock started again",
                role: str = Text::format(format_args!("{}", self.role)).as_str(),
                back_ms: u64 = (back * 1_000.0) as u64
            );
        } else if back > 0.0 {
            return;
        }
        self.newest = Some(at);
    }
}

/// What a lock holds, also after a panic elsewhere: a feeder is whole between two calls.
fn unpoisoned<T>(held: Result<T, PoisonError<T>>) -> T {
    held.unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::{EVERY_DEFAULT, PlanPace};
    use sw_tree::live::{Model, Plan};
    use sw_tree::typed::{Device, Value};
    use wire_weaver::call::Error;
    use ww_si::Millis;

    /// A model that reads its values again each `EVERY` ms; 0 for once.
    #[derive(Default)]
    struct Read<const EVERY: u32>;

    impl<const EVERY: u32> Model for Read<EVERY> {
        const READ_EVERY: Option<Millis<u32>> = if EVERY == 0 { None } else { Some(Millis::new(EVERY)) };

        async fn plan(_device: &Device) -> Result<Plan, Error> {
            Ok(Plan::new())
        }

        fn take(&mut self, _value: &Value) -> Result<(), Error> {
            Ok(())
        }
    }

    fn pace<M: Model>(plan: &Plan) -> Option<Millis<u32>> {
        let pace = PlanPace::default();
        pace.told::<M>()(plan);
        pace.0.get().copied()
    }

    #[test]
    fn the_pace_is_the_shortest_time_a_plan_asks_for() {
        let followed = Plan::new().follow("plug", &["vbus"], Millis::new(100));
        assert_eq!(pace::<Read<0>>(&followed), Some(Millis::new(100)));
        assert_eq!(pace::<Read<500>>(&followed), Some(Millis::new(100)));
        assert_eq!(pace::<Read<20>>(&followed), Some(Millis::new(20)), "what is read again counts too");
        assert_eq!(pace::<Read<500>>(&Plan::new().call("level")), Some(Millis::new(500)));
        assert_eq!(pace::<Read<0>>(&Plan::new().read("name")), Some(EVERY_DEFAULT));
    }

    #[test]
    fn an_observation_opened_anew_keeps_its_pace() {
        let pace = PlanPace::default();
        for _ in 0..2 {
            pace.told::<Read<0>>()(&Plan::new().follow("plug", &["vbus"], Millis::new(50)));
        }
        assert_eq!(pace.0.get(), Some(&Millis::new(50)));
    }
}
