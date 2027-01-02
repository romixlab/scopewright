//! The part every panel of a role's device shares: it finds the device, keeps the panel's [Model] up to date, sends
//! the panel's requests and says how each of them stands.
//!
//! A frame of a panel, as [ViewPanel](crate::ViewPanel) does it: [DevicePanel::poll], then draw [DevicePanel::model]
//! into a [DevicePanel::card], collect what the person asked for, and [DevicePanel::send] each. The model changes only
//! when the device has answered. A dangerous request waits for the person's yes: [ViewPanel](crate::ViewPanel) draws its
//! question under every panel (DEV-34).

mod items;

use crate::question::{self, About, PanelApi, Questions};
use crate::{DeviceCard, LiveFeed, Place};
use egui::{Color32, Context, Ui};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, MutexGuard};
use std::time::Duration;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_live::Feeder;
use sw_panels::{Api, Changes, Failed, LaneHost, following, run, spawn, window_time};
use sw_tree::live::{self, Change, Link, Live, Model};
use sw_tree::typed::Device;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Follow, Promise, Spec};
use ve_device::{PanelCard, State};
use ve_theme::{Tokens, Tone};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// Most changes of the device taken in one frame; the rest wait for the next one.
const CHANGES_PER_FRAME_MAX: Count<Item, u32> = Count::new(1_024);

/// How long after the device was lost it is looked for again, when the session tells of no change before.
const LOOK_AGAIN: Millis<u32> = Millis::new(1_000);

/// How long a request is on its way before its control says so: most answers come sooner, and a mark that comes and
/// goes at once is a flicker.
const WAIT_SHOWN: Millis<u32> = Millis::new(300);

/// The name of a request: of a panel the app knows, or of an item that the text of a panel names.
type Request = Cow<'static, str>;

/// The name of a call whose request has a name of its text.
const NAMED_IN_TEXT: &str = "panel.request";

/// A request on its way.
struct Waiting {
    request: Request,
    /// When it was sent, on the window's clock.
    since: Millis<u64>,
}

/// A connected device, and its kind in words.
type Connected = (Device, String);

/// What a call of the panel answers.
enum Told {
    /// The device of the role, if one is connected, and the person's open questions.
    Reached(Option<Connected>, Result<Vec<ApprovalOwned>, Failed>),
    /// The answer to a request, and what is read once, read again; `None` when another device or firmware is there now.
    Answered(Request, Result<String, Failed>, Option<Vec<Change>>),
    /// What is read once, read again.
    Read(Vec<Change>),
    /// Whether an answer to a question was given.
    Given(Result<(), Failed>),
}

/// The device of a role as a panel knows it, and the requests on their way to it.
pub struct DevicePanel<M> {
    api: Api,
    place: Place,
    feed: Feed<Told, Failed, Changes>,
    device: Option<Device>,
    /// The items that a panel made from a text follows; none for a panel of the app.
    wanted: Arc<[String]>,
    /// What the device is, "Portwright B153 rev B": the last one known, empty before the first.
    kind: String,
    follow: Option<Follow<Change>>,
    live: Live<M>,
    /// The time of the window's clock at which what is read once is read again; `None` while it is.
    read_due: Option<Millis<u64>>,
    /// A read of that is on its way: the next one waits for it, so no older value comes after a newer one.
    is_reading: bool,
    /// The window's clock at the last frame.
    now: Millis<u64>,
    waiting: Vec<Waiting>,
    /// Those of `waiting` that need no device under the role.
    apart: Vec<Request>,
    refused: BTreeMap<Request, String>,
    last: Option<Result<String, String>>,
    questions: Questions,
    /// What the device sends, on its way to the live values.
    fed: LiveFeed,
    lanes: LaneHost,
}

impl<M: Model> DevicePanel<M> {
    /// The device at `place`, looked for from the first [Self::poll] on.
    pub fn new(panel_api: PanelApi, place: Place) -> Self {
        let PanelApi { api, asking, lanes } = panel_api;
        Self {
            questions: Questions::new(asking),
            feed: following(api.clone(), |kind| {
                matches!(kind, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Approval(_))
            }),
            fed: LiveFeed::new(&lanes, &place.role),
            api,
            place,
            device: None,
            wanted: Arc::default(),
            kind: String::new(),
            follow: None,
            live: Live::default(),
            read_due: None,
            is_reading: false,
            now: Millis::new(0),
            waiting: Vec::new(),
            apart: Vec::new(),
            refused: BTreeMap::new(),
            last: None,
            lanes,
        }
    }

    /// Takes what the device and the session sent since the last frame. First in each frame; it never blocks.
    pub fn poll(&mut self, ctx: &Context) {
        self.now = window_time(ctx);
        let (api, place, wanted) = (&self.api, &self.place, &self.wanted);
        for told in self.feed.poll(ctx, || reach(api, place.clone(), Arc::clone(wanted))) {
            self.told(told.map_err(|failure| failure.to_string()), ctx);
        }
        if self.device.is_none()
            && let Some(failure) = self.feed.read_failure()
        {
            self.live.link = Link::Failed(failure.to_string());
        }
        self.follow(ctx);
        self.read_when_due(ctx);
        self.leave_no_question();
        let shown = self.waiting.iter().map(|waiting| shown_at(waiting.since)).filter(|shown| *shown > self.now).min();
        if let Some(shown) = shown {
            ctx.request_repaint_after(shown.saturating_sub(self.now).into());
        }
    }

    /// Takes the answer of one of the panel's calls, or why it gave none.
    fn told(&mut self, told: Result<Told, String>, ctx: &Context) {
        match told {
            Ok(Told::Reached(device, open)) => {
                self.reached(device, ctx);
                if open.is_err() {
                    self.feed.read_within(ctx, LOOK_AGAIN.into());
                }
                self.questions.take(open);
            }
            Ok(Told::Answered(request, result, changes)) => {
                self.answered(request, result);
                match changes {
                    Some(changes) => self.take_all(changes),
                    None => self.changed(ctx),
                }
            }
            Ok(Told::Read(changes)) => {
                self.take_all(changes);
                self.is_reading = false;
                // One that fell due while this read was on its way still comes: this one may have asked a device that left.
                let next = M::READ_EVERY.map(|every| window_time(ctx).saturating_add(widened(every)));
                self.read_due = self.read_due.or(next);
            }
            Ok(Told::Given(Ok(()))) => {}
            Ok(Told::Given(Err(failed))) => self.questions.not_answered(failed.to_string()),
            // The calls of a panel answer their failures; only the runtime's end cancels one.
            Err(why) => {
                self.waiting.clear();
                self.apart.clear();
                self.is_reading = false;
                self.last = Some(Err(why));
            }
        }
    }

    /// Answers no to the question of a request whose device went away; one that needs no device goes on.
    fn leave_no_question(&mut self) {
        if self.device.is_some() || self.waiting.len() == self.apart.len() {
            return;
        }
        if let Some(id) = self.questions.current(About::device(&self.place.role)).map(|question| question.id) {
            self.answer(id, question::left());
        }
    }

    /// Lets go of the device a request did not reach since another one, or other firmware, is there now, and looks for it
    /// anew at once: its model is read before the next request. The refused request is not sent again.
    fn changed(&mut self, ctx: &Context) {
        if self.follow.take().is_some() {
            self.fed.left();
        }
        (self.device, self.read_due) = (None, None);
        self.live.link = Link::Reading;
        self.feed.read_within(ctx, Duration::ZERO);
    }

    /// The device of the role now: a new one is followed from the start, a known one goes on.
    fn reached(&mut self, connected: Option<Connected>, ctx: &Context) {
        let Some((device, kind)) = connected else {
            self.live.gone();
            if self.follow.take().is_some() {
                self.fed.left();
            }
            (self.device, self.read_due) = (None, None);
            return;
        };
        let known = self.device.as_ref().is_some_and(|known| known.is_same_api(&device));
        if !known || self.follow.is_none() {
            if self.follow.is_some() {
                self.fed.left();
            }
            let (of, pace) = (device.clone(), self.fed.opens());
            let open = move || live::changes_planned::<M>(of.clone(), pace.told::<M>());
            self.follow = Some(Follow::spawn(self.api.runtime(), "device.follow", open));
            self.read_due = M::READ_EVERY.map(|every| window_time(ctx).saturating_add(widened(every)));
            self.refused.clear();
        } else {
            // It may have left and come back since the last look, with other firmware of the same API. What is followed ends
            // then and starts anew; what is only read says nothing.
            self.read_due = Some(window_time(ctx));
        }
        self.fed.reached(&device);
        (self.device, self.kind) = (Some(device), kind);
    }

    /// Takes the changes the device sent, and looks for the device again once they ended.
    fn follow(&mut self, ctx: &Context) {
        let Some(follow) = &mut self.follow else { return };
        let max = usize::try_from(CHANGES_PER_FRAME_MAX.get()).unwrap_or(usize::MAX);
        let changes = follow.take(max);
        // A change that was dropped may be the last one of its property: all are observed anew.
        let lost = follow.gap();
        if lost.is_some() {
            follow.restart();
        } else if follow.has_items() {
            ctx.request_repaint();
        } else if follow.ended().is_some() {
            self.follow = None;
            self.feed.read_within(ctx, LOOK_AGAIN.into());
        }
        if changes.contains(&Change::Resumed) {
            self.read_due = Some(window_time(ctx));
        }
        self.take_all(changes);
        if let Some(after) = self.fed.stands(lost, self.follow.is_none()) {
            ctx.request_repaint_after(after.into());
        }
    }

    /// Reads what is read once again when it is due.
    fn read_when_due(&mut self, ctx: &Context) {
        if self.is_reading {
            return;
        }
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
            (self.read_due, self.is_reading) = (None, true);
        }
    }

    fn take_all(&mut self, changes: Vec<Change>) {
        self.fed.take(&changes);
        for change in changes {
            self.live.take(change);
        }
    }

    fn answered(&mut self, request: Request, result: Result<String, Failed>) {
        self.waiting.retain(|waiting| waiting.request != request);
        self.apart.retain(|apart| *apart != request);
        let result = result.or_else(|failed| question::not_sent(&failed).ok_or_else(|| failed.to_string()));
        match &result {
            Ok(_) => drop(self.refused.remove(&request)),
            Err(why) => drop(self.refused.insert(request, why.clone())),
        }
        self.last = Some(result);
    }

    /// Sends the request `request` that `make` makes for the device; its answer is what was done, in words. While one
    /// of the same name is on its way, nothing is sent. A call in it that the policy asks the person about waits for
    /// their answer; a no ends the request with nothing sent.
    pub fn send<F>(&mut self, request: impl Into<Cow<'static, str>>, make: impl FnOnce(Device) -> F)
    where
        F: Future<Output = Result<String, Failed>> + Send + 'static,
    {
        let request = request.into();
        if self.is_waiting(&request) {
            return;
        }
        let Some(device) = self.device.clone() else {
            return self.answered(request, Err(Failed::new(format!("No device is connected as {}", self.place.role))));
        };
        let asked = make(device.clone());
        let named = request.clone();
        let call = async move {
            let result = asked.await;
            let changes = match result.is_ok() || device.is_current().await {
                true => Some(live::read_again::<M>(&device).await),
                false => None,
            };
            Ok(Told::Answered(named, result, changes))
        };
        match self.feed.send(|| spawn(&self.api, call_name(&request), move |_| call)) {
            Ok(()) => self.waiting.push(Waiting { request, since: self.now }),
            Err(full) => self.answered(request, Err(Failed::new(full.to_string()))),
        }
    }

    /// From now on the question before a call of the item `item` also says `what`: a loss that the effects the device
    /// declares do not name.
    pub fn explain(&mut self, item: &'static str, what: &'static str) {
        self.questions.explain(item, what);
    }

    /// Refuses the request `request` before it is sent: `why` shows at its control and in the foot, as a refusal of the
    /// device does. While one of the same name is on its way, that one's answer is waited for.
    pub fn refuse(&mut self, request: impl Into<Cow<'static, str>>, why: &impl std::fmt::Display) {
        let request = request.into();
        if self.is_waiting(&request) {
            return;
        }
        self.answered(request, Err(Failed::new(why.to_string())));
    }

    /// Sends the request `request` that needs no device under the role, as the update of one that waits in its
    /// bootloader: `asked` runs at once, and what it did shows as after [Self::send]. While one of the same name is on
    /// its way, nothing is sent.
    pub fn send_apart(
        &mut self,
        request: impl Into<Cow<'static, str>>,
        asked: impl Future<Output = Result<String, Failed>> + Send + 'static,
    ) {
        let request = request.into();
        if self.is_waiting(&request) {
            return;
        }
        let named = request.clone();
        let call = async move { Ok(Told::Answered(named, asked.await, Some(Vec::new()))) };
        match self.feed.send(|| spawn(&self.api, call_name(&request), move |_| call)) {
            Ok(()) => {
                self.waiting.push(Waiting { request: request.clone(), since: self.now });
                self.apart.push(request);
            }
            Err(full) => self.answered(request, Err(Failed::new(full.to_string()))),
        }
    }

    /// The device's state as far as it is known.
    pub fn model(&self) -> &M {
        &self.live.model
    }

    /// The command API the panel calls, which asks the person before a dangerous call.
    pub fn api(&self) -> &Api {
        &self.api
    }

    /// What the panel's small lanes are drawn on.
    pub fn lanes(&self) -> &LaneHost {
        &self.lanes
    }

    /// What takes the values the panel makes itself; `None` while the live values cannot be kept.
    pub fn feeder(&self) -> Option<MutexGuard<'_, Feeder>> {
        self.fed.feeder()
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
        self.waiting.iter().any(|waiting| waiting.request == request)
    }

    /// Whether any request waits for its answer: [Self::question] then draws every question about the device.
    pub const fn is_asking(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// What the last request did, or why it was refused: as the foot of [Self::card] says it.
    pub fn last(&self) -> Option<&Result<String, String>> {
        self.last.as_ref()
    }

    /// Draws the question of a request that waits for the person's answer, under the card. While a request waits here, a
    /// question of another panel of the same device shows here too, and either place answers it.
    pub fn question(&mut self, ui: &mut Ui) {
        if let Some(why) = self.questions.cannot_ask() {
            ve_theme::props::notice(ui, Tone::Warn, format!("Dangerous requests run without asking: {why}."));
        }
        if self.waiting.is_empty() {
            return self.questions.rest();
        }
        if let Some((id, send)) = self.questions.ui(ui, About::device(&self.place.role)) {
            self.answer(id, question::said(send));
        }
    }

    /// Gives `answer` to the question `id`.
    fn answer(&mut self, id: ApprovalId, answer: AnswerOwned) {
        let give = move |caller| async move { Ok::<_, Failed>(Told::Given(question::give(caller, id, answer).await)) };
        match self.feed.send(|| spawn(&self.api, "device.answer", give)) {
            Ok(()) => self.questions.answering(id),
            Err(full) => self.questions.not_answered(full.to_string()),
        }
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

    /// The state of the control that sends the request `request`: at work once it has been on its way for
    /// `WAIT_SHOWN`, the reason after a refusal, [Self::state] otherwise.
    pub fn state_of(&self, request: &str) -> State {
        let is_slow = |waiting: &Waiting| waiting.request == request && shown_at(waiting.since) <= self.now;
        if self.waiting.iter().any(is_slow) {
            return State::busy("asked");
        }
        match (self.state(), self.refused.get(request)) {
            (State::Ready, Some(why)) => State::refused(why.clone()),
            (state, _) => state,
        }
    }

    /// The state of what shows or sets the item `name`: disabled with the reason on a firmware without it, else
    /// [Self::state_of] the request of the same name.
    pub fn known(&self, name: &str) -> State {
        self.known_as(name, name)
    }

    /// As [Self::known], for a control of the item `name` whose request has the name `request`.
    pub fn known_as(&self, name: &str, request: &str) -> State {
        self.missing(name).map_or_else(|| self.state_of(request), State::not_now)
    }

    /// The state of the control that sends `request` while `hold`, if any, keeps it from being used.
    pub fn held(&self, request: &str, hold: Option<String>) -> State {
        held_back(self.state_of(request), hold)
    }

    /// The card the panel draws in. It opens with the device: its colour, its role and small under it what kind it
    /// is, then how it stands. Its foot says what the last request came to. The panel's own title is on its tab.
    pub fn card(&self, ui: &Ui) -> DeviceCard<'_> {
        let (name, what) = heading(&self.place.role, &self.kind);
        let card = PanelCard::new(name, what);
        let card = match role_colour(&self.place.role, &Tokens::of_ui(ui)) {
            Some(colour) => card.mark(colour),
            None => card,
        };
        let card = DeviceCard::new(card, self.last());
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

/// What the call that sends `request` is named.
fn call_name(request: &Request) -> &'static str {
    match request {
        Cow::Borrowed(name) => name,
        Cow::Owned(_) => NAMED_IN_TEXT,
    }
}

/// The device at `place`, looked for through the gate of `api`, and the person's open questions. A panel made from a
/// text follows its items `wanted`.
fn reach(api: &Api, place: Place, wanted: Arc<[String]>) -> Promise<Told, Failed> {
    run(api, Spec::read("device.reach"), move |caller| {
        let Place { role, path } = place.clone();
        let wanted = Arc::clone(&wanted);
        async move {
            let connected = match Device::reach(caller.clone(), role).await? {
                Some(device) => {
                    let kind = device.kind().await;
                    Some((device.at(path).wanting(wanted), kind))
                }
                None => None,
            };
            Ok(Told::Reached(connected, question::open(&caller).await))
        }
    })
}

/// When a request sent at `since` shows as on its way.
fn shown_at(since: Millis<u64>) -> Millis<u64> {
    since.saturating_add(widened(WAIT_SHOWN))
}

fn widened(time: Millis<u32>) -> Millis<u64> {
    Millis::new(time.get().into())
}

/// `state`, or disabled with the reason `hold` where the control could be used otherwise: one that is at work or whose
/// device is away says that first.
pub fn held_back(state: State, hold: Option<String>) -> State {
    match (state, hold) {
        (State::Ready | State::Trouble { .. }, Some(why)) => State::not_now(why),
        (state, _) => state,
    }
}

/// The first and the second line of a card: the role and the kind, or the kind alone while no role is named.
fn heading<'a>(role: &'a str, kind: &'a str) -> (&'a str, &'a str) {
    match (role, kind) {
        ("", "") => ("No device", ""),
        ("", kind) => (kind, ""),
        named => named,
    }
}

/// The colour of the device under `role`, one of the theme's categories: the same on every panel, and the next one for
/// the next number of a role: `portwright1` after `portwright0`, `b135b_2` after `b135b`. `None` without a role.
// TODO(PLAT-75): the timeline's lanes of the device take it too.
pub fn role_colour(role: &str, tokens: &Tokens) -> Option<Color32> {
    if role.is_empty() {
        return None;
    }
    let palette = &tokens.colors.cat;
    // "b135b" is the first of its kind, "b135b_2" the second.
    let next = role
        .rsplit_once('_')
        .and_then(|(board, number)| Some((board, number.parse::<u8>().ok()?.checked_sub(1)?)));
    let (name, after) = next.unwrap_or((role, 0));
    palette
        .get((name.bytes().map(usize::from).sum::<usize>() + usize::from(after)) % palette.len())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_actors::{Actors, Settings};
    use sw_commands::Commands;
    use sw_panels::{Home, LaneLooks};
    use sw_session_host::{Clock as _, SystemClock, Threads};
    use sw_tree::live::Plan;
    use sw_tree::typed::Value;
    use ve_basics::calls::im_promise::{self, Runtime, Wake};
    use wire_weaver::call::Error;

    #[test]
    fn a_card_opens_with_the_role_and_without_one_with_the_kind() {
        assert_eq!(heading("board", "Portwright B153 rev B"), ("board", "Portwright B153 rev B"));
        assert_eq!(heading("", "Portwright B153 rev B"), ("Portwright B153 rev B", ""));
        assert_eq!(heading("board", ""), ("board", ""), "not reached yet");
    }

    #[test]
    fn two_devices_of_one_product_have_two_colours() {
        let tokens = Tokens::dark();
        assert_ne!(role_colour("b135b", &tokens), role_colour("b135b_2", &tokens));
        assert_ne!(role_colour("b135b_2", &tokens), role_colour("b135b_3", &tokens));
        let first = role_colour("portwright0", &tokens);
        assert!(first.is_some());
        assert_eq!(first, role_colour("portwright0", &tokens));
        assert_ne!(first, role_colour("portwright1", &tokens));
        assert_eq!(role_colour("", &tokens), None);
    }

    /// A device of which nothing is read.
    #[derive(Default)]
    struct Nothing;

    impl Model for Nothing {
        async fn plan(_device: &Device) -> Result<Plan, Error> {
            Ok(Plan::new())
        }

        fn take(&mut self, _value: &Value) -> Result<(), Error> {
            Ok(())
        }
    }

    /// A panel of a live device, which reads nothing.
    fn live() -> DevicePanel<Nothing> {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("tester", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let (runtime, _manual) = Runtime::manual(Wake::None, im_promise::Settings::default());
        let api = PanelApi {
            api: commands.caller().promises(runtime),
            asking: Err("nothing asks here".to_owned()),
            lanes: LaneHost::new(commands, Home::default(), LaneLooks::default()),
        };
        let place = Place { role: "board".to_owned(), path: String::new() };
        let mut device = DevicePanel::<Nothing>::new(api, place);
        device.live.link = Link::Live;
        device
    }

    #[test]
    fn a_request_shows_as_on_its_way_after_a_while() {
        let mut device = live();
        device.now = Millis::new(1_000);
        device.waiting.push(Waiting { request: "meter.window".into(), since: device.now });
        assert_eq!(device.state_of("meter.window"), State::Ready, "as it was sent");
        device.now = Millis::new(1_299);
        assert_eq!(device.state_of("meter.window"), State::Ready);
        device.now = Millis::new(1_300);
        assert_eq!(device.state_of("meter.window"), State::busy("asked"));
        assert_eq!(device.state_of("meter.reset"), State::Ready, "another one is not on its way");
    }

    #[test]
    fn a_request_refused_before_it_is_sent_says_why() {
        let mut device = live();
        device.refuse("vio.level", &"the voltage is not a number");
        assert_eq!(device.last(), Some(&Err("the voltage is not a number".to_owned())));
        assert_eq!(device.state_of("vio.level"), State::refused("the voltage is not a number"));
        assert!(!device.is_waiting("vio.level"), "nothing is sent");

        device.waiting.push(Waiting { request: "meter.window".into(), since: Millis::new(0) });
        device.refuse("meter.window", &"the time is infinite");
        assert!(device.is_waiting("meter.window"), "the one on its way is waited for");
    }

    #[test]
    fn two_requests_named_in_a_text_are_told_apart() {
        let mut device = live();
        device.refuse("output.voltage".to_owned(), &"it is too high");
        assert_eq!(device.state_of("output.voltage"), State::refused("it is too high"));
        assert_eq!(device.state_of("output.enabled"), State::Ready);
        assert_eq!(call_name(&"output.voltage".to_owned().into()), NAMED_IN_TEXT);
        assert_eq!(call_name(&"meter.window".into()), "meter.window");
    }

    #[test]
    fn a_read_that_fell_due_during_another_is_not_forgotten() {
        let (mut device, ctx) = (live(), Context::default());
        // sent, and the device came back before the answer
        (device.is_reading, device.read_due) = (true, Some(Millis::new(5)));
        device.read_when_due(&ctx);
        assert_eq!(device.read_due, Some(Millis::new(5)), "one at a time");
        device.told(Ok(Told::Read(Vec::new())), &ctx);
        assert_eq!((device.is_reading, device.read_due), (false, Some(Millis::new(5))));
    }

    #[test]
    fn a_request_to_another_firmware_is_not_sent_again_and_the_device_is_looked_for() {
        let (mut device, ctx) = (live(), Context::default());
        device.waiting.push(Waiting { request: "meter.window".into(), since: Millis::new(0) });
        device.read_due = Some(Millis::new(5));
        let refused = Err(Failed::new("the device or its firmware changed since this was read: read it again"));
        device.told(Ok(Told::Answered("meter.window".into(), refused, None)), &ctx);
        assert!(!device.is_waiting("meter.window"), "it is not on its way a second time");
        assert_eq!(device.live.link, Link::Reading, "the device is read anew");
        assert_eq!(device.read_due, None, "nothing is read of the old one");
        assert!(matches!(device.last(), Some(Err(why)) if why.contains("read it again")));
    }

    #[test]
    fn a_hold_disables_what_could_be_used_and_nothing_else() {
        let hold = || Some("The meter holds it".to_owned());
        assert!(matches!(held_back(State::Ready, hold()), State::NotNow(_)));
        assert!(matches!(held_back(State::refused("no"), hold()), State::NotNow(_)));
        assert!(matches!(held_back(State::busy("asked"), hold()), State::Busy { .. }));
        assert!(matches!(held_back(State::gone("left"), hold()), State::Gone(_)));
        assert!(matches!(held_back(State::Ready, None), State::Ready));
    }
}
