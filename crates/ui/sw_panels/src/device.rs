//! The part every panel of a role's device shares: it finds the device, keeps the panel's [Model] up to date, sends
//! the panel's requests and says how each of them stands.
//!
//! A frame of a panel: [DevicePanel::poll], then draw [DevicePanel::model] into a [DevicePanel::card], collect what
//! the person asked for, and [DevicePanel::send] each. The model changes only when the device has answered.

use crate::{Api, Changes, Failed, Place, following, run, spawn};
use egui::Context;
use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_tree::live::{self, Change, Link, Live, Model};
use sw_tree::typed::Device;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Follow, Promise, Spec};
use ve_device::{PanelCard, State};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// Most changes of the device taken in one frame; the rest wait for the next one.
const CHANGES_PER_FRAME_MAX: Count<Item, u32> = Count::new(1_024);

/// How long after the device was lost it is looked for again, when the session tells of no change before.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// What a call of the panel answers.
enum Told {
    /// The device of the role, if one is connected.
    Reached(Option<Device>),
    /// The answer to a request, and what is read once, read again.
    Answered(&'static str, Result<String, Failed>, Vec<Change>),
    /// What is read once, read again.
    Read(Vec<Change>),
}

/// The device of a role as a panel knows it, and the requests on their way to it.
pub struct DevicePanel<M> {
    api: Api,
    place: Place,
    feed: Feed<Told, Failed, Changes>,
    device: Option<Device>,
    follow: Option<Follow<Change>>,
    live: Live<M>,
    /// The time of the window's clock at which what is read once is read again; `None` while it is.
    read_due: Option<Millis<u64>>,
    waiting: Vec<&'static str>,
    refused: BTreeMap<&'static str, String>,
    last: Option<Result<String, String>>,
}

impl<M: Model> DevicePanel<M> {
    /// The device at `place`, looked for from the first [Self::poll] on.
    pub fn new(api: Api, place: Place) -> Self {
        Self {
            feed: following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles)),
            api,
            place,
            device: None,
            follow: None,
            live: Live::default(),
            read_due: None,
            waiting: Vec::new(),
            refused: BTreeMap::new(),
            last: None,
        }
    }

    /// Takes what the device and the session sent since the last frame. First in each frame; it never blocks.
    pub fn poll(&mut self, ctx: &Context) {
        let (api, role) = (&self.api, &self.place.role);
        for told in self.feed.poll(ctx, || reach(api, role.clone())) {
            match told {
                Ok(Told::Reached(device)) => self.reached(device, ctx),
                Ok(Told::Answered(request, result, changes)) => {
                    self.answered(request, result);
                    self.take_all(changes);
                }
                Ok(Told::Read(changes)) => {
                    self.take_all(changes);
                    self.read_due = M::READ_EVERY.map(|every| window_time(ctx).saturating_add(widened(every)));
                }
                // The calls of a panel answer their failures; only the runtime's end cancels one.
                Err(failure) => {
                    self.waiting.clear();
                    self.last = Some(Err(failure.to_string()));
                }
            }
        }
        if self.device.is_none()
            && let Some(failure) = self.feed.read_failure()
        {
            self.live.link = Link::Failed(failure.to_string());
        }
        self.follow(ctx);
        self.read_when_due(ctx);
    }

    /// The device of the role now: a new one is followed from the start, a known one goes on.
    fn reached(&mut self, device: Option<Device>, ctx: &Context) {
        let Some(device) = device else {
            self.live.gone();
            (self.device, self.follow, self.read_due) = (None, None, None);
            return;
        };
        let known = self.device.as_ref().is_some_and(|known| known.api() == device.api());
        if !known || self.follow.is_none() {
            let of = device.clone();
            self.follow = Some(Follow::spawn(self.api.runtime(), "device.follow", move || live::changes::<M>(of.clone())));
            self.read_due = M::READ_EVERY.map(|every| window_time(ctx).saturating_add(widened(every)));
            self.refused.clear();
        }
        self.device = Some(device);
    }

    /// Takes the changes the device sent, and looks for the device again once they ended.
    fn follow(&mut self, ctx: &Context) {
        let Some(follow) = &mut self.follow else { return };
        let max = usize::try_from(CHANGES_PER_FRAME_MAX.get()).unwrap_or(usize::MAX);
        let changes = follow.take(max);
        // A change that was dropped may be the last one of its property: all are observed anew.
        if follow.gap().is_some() {
            follow.restart();
        } else if follow.has_items() {
            ctx.request_repaint();
        } else if follow.ended().is_some() {
            self.follow = None;
            self.feed.read_within(ctx, LOOK_AGAIN);
        }
        if changes.contains(&Change::Resumed) {
            self.read_due = Some(window_time(ctx));
        }
        self.take_all(changes);
    }

    /// Reads what is read once again when it is due.
    fn read_when_due(&mut self, ctx: &Context) {
        let now = window_time(ctx);
        let (Some(due), Some(device)) = (self.read_due, &self.device) else {
            return;
        };
        if now < due {
            return ctx.request_repaint_after(due.saturating_sub(now).into());
        }
        let device = device.clone();
        let read = async move { Ok(Told::Read(live::read_again::<M>(&device).await)) };
        // With too many calls on their way it stays due.
        if self.feed.send(|| spawn(&self.api, "device.read", move |_| read)).is_ok() {
            self.read_due = None;
        }
    }

    fn take_all(&mut self, changes: Vec<Change>) {
        for change in changes {
            self.live.take(change);
        }
    }

    fn answered(&mut self, request: &'static str, result: Result<String, Failed>) {
        self.waiting.retain(|waiting| *waiting != request);
        let result = result.map_err(|failed| failed.to_string());
        match &result {
            Ok(_) => drop(self.refused.remove(request)),
            Err(why) => drop(self.refused.insert(request, why.clone())),
        }
        self.last = Some(result);
    }

    /// Sends the request `request` that `make` makes for the device; its answer is what was done, in words. While one
    /// of the same name is on its way, nothing is sent.
    pub fn send<F>(&mut self, request: &'static str, make: impl FnOnce(Device) -> F)
    where
        F: Future<Output = Result<String, Failed>> + Send + 'static,
    {
        if self.is_waiting(request) {
            return;
        }
        let Some(device) = self.device.clone() else {
            return self.answered(request, Err(Failed::new(format!("No device is connected as {}", self.place.role))));
        };
        let asked = make(device.clone());
        let call = async move {
            let result = asked.await;
            Ok(Told::Answered(request, result, live::read_again::<M>(&device).await))
        };
        match self.feed.send(|| spawn(&self.api, request, move |_| call)) {
            Ok(()) => self.waiting.push(request),
            Err(full) => self.answered(request, Err(Failed::new(full.to_string()))),
        }
    }

    /// The device's state as far as it is known.
    pub fn model(&self) -> &M {
        &self.live.model
    }

    /// Where the panel stands with its device.
    pub fn link(&self) -> &Link {
        &self.live.link
    }

    /// Where the panel finds its device.
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// Why the item `name` of the model's plan cannot be had: `plug.vbus`. `None` for one that can.
    pub fn missing(&self, name: &str) -> Option<&str> {
        self.live.missing(name)
    }

    /// Every item of the model's plan that cannot be had, with the reason.
    pub fn all_missing(&self) -> impl Iterator<Item = (&str, &str)> {
        self.live.all_missing()
    }

    /// Whether the request `request` is on its way.
    pub fn is_waiting(&self, request: &str) -> bool {
        self.waiting.contains(&request)
    }

    /// What the last request did, or why it was refused: for [outcome](crate::outcome) at the panel's foot.
    pub fn last(&self) -> Option<&Result<String, String>> {
        self.last.as_ref()
    }

    /// The state of a part that only shows a value.
    pub fn state(&self) -> State {
        match &self.live.link {
            Link::Reading => State::unread("Not read from the device yet."),
            Link::Live => State::Ready,
            Link::Away => State::gone("The device is not connected: this is its last value."),
            Link::Absent => State::gone("No device is connected under this role."),
            Link::Failed(why) => State::gone(why.clone()),
        }
    }

    /// The state of the control that sends the request `request`: at work while it is on its way, the reason after a
    /// refusal, [Self::state] otherwise.
    pub fn state_of(&self, request: &str) -> State {
        if self.is_waiting(request) {
            return State::busy("asked");
        }
        match (self.state(), self.refused.get(request)) {
            (State::Ready, Some(why)) => State::refused(why.clone()),
            (state, _) => state,
        }
    }

    /// The card the panel `title` draws in, which says how the device stands.
    pub fn card<'a>(&'a self, title: &'a str) -> PanelCard<'a> {
        let card = PanelCard::new(title, &self.place.role);
        match &self.live.link {
            Link::Reading => card.state(State::busy("reading")).note("Reads the state of every part."),
            Link::Live => card,
            Link::Away => card
                .state(State::gone("The device left."))
                .trouble("Not connected.", "The last values stay, greyed."),
            Link::Absent => card
                .state(State::gone("No device is connected under this role."))
                .trouble("Not connected.", "The panel fills once the device is."),
            Link::Failed(why) => card.state(State::trouble("failed", why.clone())).trouble("Could not be read:", why),
        }
    }
}

/// The device of `role`, looked for through the gate of `api`.
fn reach(api: &Api, role: String) -> Promise<Told, Failed> {
    run(api, Spec::read("device.reach"), move |caller| {
        let role = role.clone();
        async move { Ok(Told::Reached(Device::reach(caller, role).await?)) }
    })
}

/// The time on the window's clock, the start when it is not a time.
fn window_time(ctx: &Context) -> Millis<u64> {
    let time = Duration::try_from_secs_f64(ctx.input(|i| i.time)).unwrap_or_default();
    Millis::new(u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
}

fn widened(time: Millis<u32>) -> Millis<u64> {
    Millis::new(time.get().into())
}
