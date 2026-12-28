//! One dongle of the farm: what follows it, and the request on its way to it.

use egui::Context;
use futures_lite::stream::{self, Stream, StreamExt as _};
use portwright_api::{PowerError, VbusMode, VbusState};
use sw_api::Caller;
use sw_device_panels::{LiveFeed, PlanPace};
use sw_panels::{Api, Failed, LaneHost};
use sw_portwright::power::{Power, state_text};
use sw_portwright::words;
use sw_portwright_farm::{Distant, Dongle, Glance, Presence, Standing};
use sw_tree::live::{self, Change, Link, Live};
use sw_tree::typed::Device;
use ve_basics::calls::im_promise::Follow;
use ve_device::{Number, State};
use wire_weaver::call::{Error, ErrorKind};
use ww_si::units::Item;
use ww_si::{Count, Millis, Second};

/// Most changes of one dongle taken in a frame; the rest wait for the next one.
const CHANGES_PER_FRAME_MAX: Count<Item, u32> = Count::new(256);
/// How long after a dongle was lost it is looked for again.
const LOOK_AGAIN: Millis<u64> = Millis::new(1_000);
/// The same for one too old to talk to: only another firmware changes that.
const LOOK_AGAIN_OLD: Millis<u64> = Millis::new(5_000);
/// How long after its tile left the view a dongle is still followed closely, so that scrolling back costs nothing.
const NEAR_FOR: Millis<u64> = Millis::new(500);
/// How long a power cycle of the farm cuts plug VBUS.
pub(super) const CYCLE_OFF: Millis<u32> = Millis::new(500);

/// The switch of the plug, its state and its cycle, by their names in the API.
const SWITCH: &str = "plug.vbus_mode";
const VBUS: &str = "plug.vbus";
const CYCLE: &str = "plug.vbus_cycle";

/// How closely a dongle is followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pace {
    /// As its tile shows it.
    Near,
    /// About once a second, for the counts and the buttons.
    Far,
}

/// What the follow of a dongle tells.
enum News {
    /// The dongle answers.
    Reached(Device),
    /// It answers no introspection.
    Old,
    /// What a model takes.
    Change(Change),
}

impl News {
    /// What it tells of the dongle's values.
    fn change(&self) -> Option<&Change> {
        match self {
            Self::Change(change) => Some(change),
            Self::Reached(_) | Self::Old => None,
        }
    }
}

/// What a person asked of one dongle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Request {
    /// The plug's switch on or off.
    Switch(bool),
    /// Plug VBUS cut for [CYCLE_OFF].
    Cycle,
    /// The session connects it.
    Connect,
}

/// One dongle, followed.
#[derive(Default)]
pub(super) struct Member {
    live: Live<Glance>,
    /// What the dongle sends, on its way to the live values; `None` before the first follow. It stays while the dongle
    /// is away, and with it the tracks.
    fed: Option<LiveFeed>,
    device: Option<Device>,
    follow: Option<(Pace, Follow<News>)>,
    is_old: bool,
    /// The next [Change::Up] is of the connection whose values are shown: only the pace changed.
    keeps: bool,
    /// When the dongle is looked for again.
    again: Option<Millis<u64>>,
    /// Until when it is followed closely.
    near_until: Millis<u64>,
    request: Option<Request>,
    /// When the dongle said that the running cycle has cut its plug.
    cut_since: Option<Millis<u64>>,
    /// Why the last request was refused.
    refused: Option<String>,
}

/// What the dongle connected as `role` tells at `pace`; the plan of it goes to `plan`.
fn news((caller, role): (Caller, String), pace: Pace, plan: PlanPace) -> impl Stream<Item = News> + Send + 'static {
    stream::once_future(async move {
        match Device::reach(caller, role).await {
            Ok(Some(device)) => {
                let changes = match pace {
                    Pace::Near => live::changes_planned::<Glance>(device.clone(), plan.told::<Glance>()).boxed(),
                    Pace::Far => live::changes_planned::<Distant>(device.clone(), plan.told::<Distant>()).boxed(),
                };
                stream::once(News::Reached(device)).chain(changes.map(News::Change)).boxed()
            }
            Ok(None) => stream::empty().boxed(),
            Err(error) if is_old(&error) => stream::once(News::Old).boxed(),
            Err(error) => stream::once(News::Change(Change::Failed(error.to_string()))).boxed(),
        }
    })
    .flatten()
}

/// Whether `error` says that the dongle answers no introspection.
fn is_old(error: &Error) -> bool {
    error.kind() == ErrorKind::Unimplemented
}

impl Member {
    /// Its tile is in view at `now`.
    pub fn is_seen(&mut self, now: Millis<u64>) {
        self.near_until = now.saturating_add(NEAR_FOR);
    }

    /// Whether it is followed as closely as its tile shows it.
    pub fn is_near(&self) -> bool {
        matches!(self.follow, Some((Pace::Near, _)))
    }

    /// Takes what the dongle sent since the last frame, and follows it as `dongle` and its tile's place want it.
    pub fn poll(&mut self, (api, lanes): (&Api, &LaneHost), dongle: &Dongle, ctx: &Context, now: Millis<u64>) {
        let role = dongle.role.as_ref().filter(|_| dongle.presence == Presence::Open);
        let Some(role) = role else {
            if let (Some(_), Some(fed)) = (self.follow.take(), &mut self.fed) {
                fed.left();
            }
            (self.device, self.again, self.is_old) = (None, None, false);
            return self.live.gone();
        };
        self.take(ctx, now);
        let pace = if now < self.near_until { Pace::Near } else { Pace::Far };
        let is_due = match (&self.follow, self.again) {
            (Some((at, _)), _) => *at != pace,
            (None, Some(again)) => now >= again,
            (None, None) => true,
        };
        if is_due {
            self.open((api, lanes), role.clone(), pace);
        } else if let Some(again) = self.again {
            ctx.request_repaint_after(again.saturating_sub(now).into());
        }
        if pace == Pace::Near {
            ctx.request_repaint_after(self.near_until.saturating_sub(now).into());
        }
    }

    fn open(&mut self, (api, lanes): (&Api, &LaneHost), role: String, pace: Pace) {
        let fed = self.fed.take().filter(|fed| fed.role() == role);
        let plan = self.fed.insert(fed.unwrap_or_else(|| LiveFeed::new(lanes, &role))).opens();
        let caller = sw_panels::caller(api);
        let open = move || news((caller.clone(), role.clone()), pace, plan.clone());
        self.follow = Some((pace, Follow::spawn(api.runtime(), "farm.follow", open)));
        self.again = None;
        if matches!(self.live.link, Link::Away | Link::Absent) {
            self.live.link = Link::Reading;
        }
    }

    fn take(&mut self, ctx: &Context, now: Millis<u64>) {
        let Some((_, follow)) = &mut self.follow else { return };
        let max = usize::try_from(CHANGES_PER_FRAME_MAX.get()).unwrap_or(usize::MAX);
        let told = follow.take(max);
        // a change that was dropped may be the last one of its property: all are observed anew
        let lost = follow.gap();
        if lost.is_some() {
            follow.restart();
        } else if follow.has_items() {
            ctx.request_repaint();
        } else if follow.ended().is_some() {
            self.follow = None;
        }
        self.feed(&told);
        for news in told {
            self.hear(news);
        }
        if let Some(fed) = &mut self.fed
            && let Some(after) = fed.stands(lost, self.follow.is_none())
        {
            ctx.request_repaint_after(after.into());
        }
        if self.follow.is_none() {
            self.device = None;
            let after = if self.is_old { LOOK_AGAIN_OLD } else { LOOK_AGAIN };
            self.again = Some(now.saturating_add(after));
        }
        self.cut_since = match (self.request, self.power().is_on()) {
            (Some(Request::Cycle), false) => self.cut_since.or(Some(now)),
            _ => None,
        };
    }

    /// Gives what the dongle told to the live values, before the model takes it.
    fn feed(&mut self, told: &[News]) {
        let Some(fed) = &mut self.fed else { return };
        // a follow reaches its dongle before it tells of any change
        for news in told {
            if let News::Reached(device) = news {
                fed.reached(device);
            }
        }
        fed.take(told.iter().filter_map(News::change));
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Reached(device) => {
                let known = self.device.replace(device);
                let is_same = known.is_some_and(|known| Some(known.api()) == self.device.as_ref().map(Device::api));
                self.keeps = is_same && self.live.link == Link::Live;
                self.is_old = false;
            }
            News::Old => (self.is_old, self.device) = (true, None),
            News::Change(Change::Up) if std::mem::take(&mut self.keeps) => {}
            News::Change(change) => self.live.take(change),
        }
    }

    /// The last values.
    pub fn glance(&self) -> &Glance {
        &self.live.model
    }

    /// The last values of the plug and the meter.
    pub fn power(&self) -> &Power {
        &self.live.model.power
    }

    /// The dongle, while it answers.
    pub fn device(&self) -> Option<&Device> {
        self.device.as_ref()
    }

    /// The request on its way.
    pub fn request(&self) -> Option<Request> {
        self.request
    }

    /// Why the last request was refused.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// How it stands, as `dongle` lists it.
    pub fn standing(&self, dongle: &Dongle) -> Standing {
        Standing::of(&dongle.presence, (&self.live.link, self.is_old), self.power())
    }

    /// Why its firmware does not serve `name`; `None` when it does.
    fn missing(&self, name: &str) -> Option<&str> {
        let lacks = self.device.as_ref().is_some_and(|device| !device.has(name));
        self.live.missing(name).or(lacks.then_some("this firmware does not have it"))
    }

    /// Why its switch takes no click; `None` when it takes one.
    pub fn holds_switch(&self, standing: &Standing) -> Option<String> {
        standing.holds_switch(self.power(), self.missing(SWITCH).or_else(|| self.missing(VBUS)))
    }

    /// Why its plug is not cycled; `None` when it can be.
    pub fn holds_cycle(&self, standing: &Standing) -> Option<String> {
        if let Some(why) = self.holds_switch(standing) {
            Some(why)
        } else if let Some(why) = self.missing(CYCLE) {
            Some(format!("Plug VBUS cannot be cycled: {why}."))
        } else {
            (!self.power().is_on()).then(|| "Plug VBUS is off, so there is nothing to cycle.".to_owned())
        }
    }

    /// The running cycle as the switch shows it, without the time where there `is_little_room`; `None` while none runs.
    pub fn cycling(&self, now: Millis<u64>, is_little_room: bool) -> Option<State> {
        if self.request != Some(Request::Cycle) {
            return None;
        }
        let Some(since) = self.cut_since else {
            return Some(State::busy("asked"));
        };
        let (off, whole) = (now.saturating_sub(since).get() as f64, f64::from(CYCLE_OFF.get()));
        let word = if is_little_room {
            "cycle".to_owned()
        } else {
            format!("off {}", Number::secs(Some((off.min(whole) / 10.0).floor() / 100.0)))
        };
        Some(State::busy(word).at((off / whole).min(1.0) as f32))
    }

    /// Notes that `request` is on its way.
    pub fn asks(&mut self, request: Request) {
        (self.request, self.refused, self.cut_since) = (Some(request), None, None);
    }

    /// Notes what the request on its way came to.
    pub fn answered(&mut self, result: &Result<(), String>) {
        (self.request, self.cut_since) = (None, None);
        self.refused = result.as_ref().err().cloned();
    }

    /// The call that switches the plug, with its last limits; why there is none.
    pub fn switch(&self, on: bool) -> Result<impl Future<Output = Result<(), Failed>> + Send + use<>, String> {
        let device = self.reached()?;
        let mode = match on {
            true => self.power().limits.mode().map_err(|why| why.to_string())?,
            false => VbusMode::ForceOff,
        };
        Ok(async move {
            let written = device.write::<_, PowerError>(SWITCH, &mode).await;
            written.map_err(|refused| words::told(refused).into())
        })
    }

    /// The call that cuts the plug for [CYCLE_OFF] and waits until it is back; why there is none.
    pub fn cycle(&self) -> Result<impl Future<Output = Result<(), Failed>> + Send + use<>, String> {
        let device = self.reached()?;
        Ok(async move {
            let args = (Second::from(CYCLE_OFF), false, None::<Second>);
            match device.ask::<_, VbusState, PowerError>(CYCLE, &args).await.map_err(words::told)? {
                VbusState::On => Ok(()),
                state => Err(Failed::new(format!("VBUS did not come back. It is {}", state_text(state)))),
            }
        })
    }

    fn reached(&self) -> Result<Device, String> {
        self.device.clone().ok_or_else(|| "It does not answer.".to_owned())
    }
}
