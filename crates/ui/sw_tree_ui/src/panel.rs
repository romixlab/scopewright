//! The generic device view's panel: reaches the device of its role as the session's devices and roles change, draws
//! its API's tree, and sends what the tree asks for; never blocks.

use crate::dedicated::{self, Walked};
use crate::folding;
use crate::level::{self, Draw};
use crate::question::{self, Guard};
use crate::request::{self, Ask, Done, Opening, Pending};
use crate::state::{Answer, Indices, Last, Op, Places, Settings};
use crate::watching::Lives;
use egui::{ScrollArea, Ui};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use sw_tree::{Flow, Path, Reached, Watch};
use ve_basics::calls::im_promise::{Failure, Follow, Spec};
use ve_basics::calls::{Feed, Full};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_self::ApiBundleOwned;
use ww_si::Millis;

/// The generic view of the device of one role.
pub struct TreePanel {
    api: Api,
    role: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reached, String>>,
    /// The API the device served when last connected: the places belong to it, kept while the device is away.
    served: Option<String>,
    places: Places,
    lives: Lives,
    /// The ticket of the last request sent; 0 is never one.
    ticket: u64,
    /// "Open all" waits for the arrays on its way.
    walking: bool,
    /// A request was sent since none waited last.
    sent: bool,
    /// What the last action that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// The caller of its own that asks the person's questions; it leaves with the view, withdrawing them.
    asking: Option<sw_panels::Asking>,
    /// Whether calls ask, and the policy.
    guard: Guard,
    /// When, in the frames' time in seconds, the open questions are read next.
    next_asked: f64,
}

/// How often the open questions are read while a call waits.
const ASKED_EVERY: Millis<u32> = Millis::new(250);

impl TreePanel {
    /// The view of the device of `role` on `asking`, a caller of its own: a call the policy asks the person about
    /// waits for their answer under its row (DEV-27).
    pub fn asking(asking: sw_panels::Asking, role: String) -> Self {
        let mut panel = Self::new(asking.api().clone(), role);
        panel.asking = Some(asking);
        panel.guard.cannot_ask = None;
        panel
    }

    /// The view of the device of `role`, over `api`, the command API behind its gate: its calls never wait for the
    /// person's answer, since it has no caller of its own that asks.
    pub fn new(api: Api, role: String) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self {
            api,
            role,
            feed,
            reached: None,
            served: None,
            places: Places::default(),
            lives: Lives::default(),
            ticket: 0,
            walking: false,
            sent: false,
            failed: None,
            asking: None,
            guard: Guard {
                cannot_ask: Some("it has no caller of its own that asks".to_owned()),
                policy: None,
            },
            next_asked: 0.0,
        }
    }

    /// Why its calls run without asking, said in the header.
    #[must_use]
    pub fn cannot_ask(mut self, why: String) -> Self {
        self.guard.cannot_ask = Some(why);
        self
    }

    /// How many streams it watches.
    pub fn watched(&self) -> usize {
        self.lives.len()
    }

    /// The id the folds of the view are kept under: of its role, not of where it is drawn, which changes when the
    /// frame around it starts to scroll.
    fn base(&self) -> egui::Id {
        egui::Id::new(("sw_tree_ui::device-api", &self.role))
    }

    /// A frame of the view with `settings`: reaches the device when its role changed, takes the answers and the
    /// stream items that came, draws, and sends what the drawing asked for.
    pub fn ui(&mut self, ui: &mut Ui, settings: &mut Settings) {
        let (api, role) = (&self.api, self.role.clone());
        let reach = move |api| sw_panels::answered(request::reach(api, role.clone()));
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("tree.reach"), reach)) {
            self.finish(done);
        }
        if self.sent && self.feed.commands_waiting() == 0 {
            self.sent = false;
            self.lost();
        }
        self.lives.poll(ui.ctx(), &mut self.places);
        self.read_asked(ui);
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        let Some((named, model)) = self.reached(ui) else { return };
        let mut asks = Vec::new();
        let base = self.base();
        let mut draw = Draw {
            model: &model,
            settings,
            places: &mut self.places,
            lives: &self.lives,
            asks: &mut asks,
            guard: &self.guard,
            base,
        };
        crate::header::header(&mut draw, ui, &named, self.walking);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if !draw.settings.hide_docs {
                crate::docs::draw(ui, &model.root.docs);
            }
            level::level(&mut draw, ui, &model.root, &Path::root());
        });
        if self.walking {
            asks.push(Ask::OpenAll);
        }
        for ask in asks {
            match ask {
                Ask::Fold { at, open } => {
                    folding::fold(ui.ctx(), self.base(), &model, &self.places, &at, open);
                }
                ask => self.ask(ask, &model),
            }
        }
    }

    /// The API of the device reached, or what stands in its place drawn.
    fn reached(&mut self, ui: &mut Ui) -> Option<(String, Arc<ApiBundleOwned>)> {
        match &self.reached {
            None => {
                ui.muted_label(format!("Reaching {}…", self.role));
            }
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The device of {} cannot be reached: {why}", self.role));
            }
            Some(Ok(Reached::Absent)) => {
                let waiting = ui.label(format!("No device connected as {}, waiting", self.role));
                Tip::new("No device")
                    .text("The view opens the device by itself once it is connected, on the Devices page or by an agent")
                    .show(waiting);
                let connect = Tip::new("Reconnect")
                    .text(format!("Connect the device of {}", self.role))
                    .show(ui.button("Reconnect"));
                if connect.clicked() {
                    self.ask_connect();
                }
            }
            Some(Ok(Reached::Up { model: None, .. })) => {
                ve_theme::props::notice(ui, Tone::Crit, "The device answers no introspection of its API.");
                ve_theme::props::notice(ui, Tone::Crit, "Probably the device has introspect disabled?");
            }
            Some(Ok(Reached::Up { api, model: Some(model) })) => return Some((api.clone(), model.clone())),
        }
        None
    }

    fn ask_connect(&mut self) {
        let role = self.role.clone();
        if self.request("tree.connect", |api| request::connect(api, role)).is_err() {
            self.failed = Some("Reconnect was not sent: too many requests wait".to_owned());
        }
    }

    /// The next request's ticket.
    fn next_ticket(&mut self) -> u64 {
        self.ticket = self.ticket.saturating_add(1);
        self.ticket
    }

    fn ask(&mut self, ask: Ask, model: &ApiBundleOwned) {
        let role = self.role.clone();
        match ask {
            Ask::Indices(path) => {
                let at = path.clone();
                if self.request("tree.indices", |api| request::indices(api, role, at)).is_err() {
                    self.places.entry(&path).indices = None;
                }
            }
            Ask::Request { path, op, bytes } => {
                let ticket = self.next_ticket();
                let at = path.clone();
                let sent = self.request("tree.request", |api| request::request(api, role, at, op, bytes, ticket));
                self.places.entry(&path).last = Some(waiting(op, ticket, sent));
            }
            Ask::Watch { path, args } => self.watch(path, args),
            Ask::Observe(path) => self.observe(path),
            Ask::Stop(path) => self.lives.stop(&path, &mut self.places),
            Ask::Views(views) => self.open_views(views),
            Ask::OpenAll => self.walk(model),
            Ask::Answer { .. } | Ask::Policy(_) => self.give(ask),
            // The frame folds: it has the context the folds are kept in.
            Ask::Fold { .. } => {}
        }
    }

    /// Opens `views` of the device beside this one.
    fn open_views(&mut self, views: Vec<Opening>) {
        let role = self.role.clone();
        if self.request("tree.views", |api| request::views(api, role, views)).is_err() {
            self.failed = Some("The views were not opened: too many requests wait".to_owned());
        }
    }

    /// Sends the person's answer to a question, or the policy the header's switch changed.
    fn give(&mut self, ask: Ask) {
        match ask {
            Ask::Answer { approval, run } => {
                if self.request("tree.answer", |api| request::answer(api, approval, run)).is_err() {
                    self.failed = Some("The answer was not sent: too many requests wait".to_owned());
                }
            }
            Ask::Policy(policy) => {
                self.guard.policy = Some(policy.clone());
                if self.request("tree.policy", |api| request::set_policy(api, policy)).is_err() {
                    self.failed = Some("The policy was not changed: too many requests wait".to_owned());
                }
            }
            _ => {}
        }
    }

    /// Reads the person's open questions and the policy: once, then every [ASKED_EVERY] while a call that may ask
    /// waits. A view that cannot ask reads nothing.
    fn read_asked(&mut self, ui: &Ui) {
        if self.guard.cannot_ask.is_some() || !matches!(self.reached, Some(Ok(Reached::Up { .. }))) {
            return;
        }
        let waits = self.places.iter_mut().any(|(_, place)| {
            let last = place.last.as_ref();
            last.is_some_and(|last| last.op != Op::Read && matches!(last.answer, Answer::Waiting | Answer::Asking(_)))
        });
        if !waits && self.guard.policy.is_some() {
            return;
        }
        let now = sw_panels::across::time(ui.ctx());
        if now >= self.next_asked && self.request("tree.asked", request::asked).is_ok() {
            self.next_asked = now + f64::from(ASKED_EVERY.get()) / 1_000.0;
        }
        if waits {
            ui.ctx().request_repaint_after(Duration::from_millis(u64::from(ASKED_EVERY.get())));
        }
    }

    /// Cancels every question of the view still open: the device went away.
    fn cancel_asked(&mut self) {
        let open: Vec<_> = self
            .places
            .iter_mut()
            .filter_map(|(_, place)| match place.last.as_mut().map(|last| &mut last.answer) {
                Some(answer @ Answer::Asking(_)) => match std::mem::replace(answer, Answer::Waiting) {
                    Answer::Asking(asked) => Some(asked.approval),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for approval in open {
            if self.request("tree.answer", |api| request::answer(api, approval, false)).is_err() {
                self.failed = Some("A question of a device gone was not cancelled: too many requests wait".to_owned());
            }
        }
    }

    /// Opens the stream at `path` with the bytes of its arguments `args` and watches it, unless [`LIVE_MAX`] others
    /// are watched.
    ///
    /// [`LIVE_MAX`]: crate::watching::LIVE_MAX
    fn watch(&mut self, path: Path, args: Vec<u8>) {
        let ticket = self.next_ticket();
        let (caller, role, at) = (sw_panels::caller(&self.api), self.role.clone(), path.clone());
        let open = move || request::watch(caller.clone(), role.clone(), &at, args.clone());
        let runtime = self.api.runtime();
        let added = self.lives.add(path.clone(), ticket, || Follow::spawn(runtime, "tree.watch", open));
        let place = self.places.entry(&path);
        let mut watch = Watch::new();
        place.last = Some(match added {
            Ok(()) => Last { op: Op::Call, answer: Answer::Waiting, ticket },
            Err(why) => {
                watch.set(Flow::Failed(why.clone()));
                Last::refused(Op::Call, why)
            }
        });
        place.watch = Some(watch);
    }

    /// Observes the property at `path` and watches its values, unless as many others are watched as may be. Its last
    /// answer stays: observing asks nothing of its own place.
    fn observe(&mut self, path: Path) {
        let ticket = self.next_ticket();
        let (caller, role, at) = (sw_panels::caller(&self.api), self.role.clone(), path.clone());
        let open = move || request::observe(caller.clone(), role.clone(), &at);
        let runtime = self.api.runtime();
        let added = self.lives.add(path.clone(), ticket, || Follow::spawn(runtime, "tree.observe", open));
        let mut watch = Watch::new();
        if let Err(why) = added {
            watch.set(Flow::Failed(why));
        }
        self.places.entry(&path).watch = Some(watch);
    }

    /// Sends the request `make` makes, `name`, once.
    fn request(&mut self, name: &'static str, make: impl FnOnce(Caller) -> Pending) -> Result<(), Full> {
        let api = &self.api;
        let sent = self.feed.send(|| sw_panels::spawn(api, name, |caller| sw_panels::answered(make(caller))));
        self.sent |= sent.is_ok();
        sent
    }

    /// No request waits: one lost on its way leaves no place waiting for its answer. A watched stream's opening is
    /// answered by its stream.
    fn lost(&mut self) {
        let lost = || "no answer came".to_owned();
        for (path, place) in self.places.iter_mut() {
            if place.indices == Some(Indices::Asked) {
                place.indices = Some(Indices::Failed(lost()));
            }
            let waits = place.last.as_mut().filter(|last| last.answer == Answer::Waiting);
            if let Some(last) = waits.filter(|_| !self.lives.is_live(path)) {
                last.answer = Answer::Failed(lost());
            }
        }
    }

    /// Goes on with "open all": reads the arrays on the way, then opens every view.
    fn walk(&mut self, model: &ApiBundleOwned) {
        let mut asks = Vec::new();
        let walked = dedicated::walk_on(model, &mut self.places, &mut asks);
        self.walking = walked == Walked::Reading;
        for ask in asks {
            self.ask(ask, model);
        }
        match walked {
            Walked::Reading => {}
            Walked::Open(views) => self.ask(Ask::Views(views), model),
            Walked::Failed(why) => self.failed = Some(why),
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.failed = Some(format!("A request failed: {failure}"));
                return;
            }
        };
        match done {
            Done::Reached(reached) => self.reach(reached),
            Done::Indices { path, result } => {
                self.places.entry(&path).indices = Some(result.map_or_else(Indices::Failed, Indices::Known));
            }
            Done::Answer { path, ticket, answer } => {
                let place = self.places.entry(&path);
                if let Some(last) = place.last.as_mut().filter(|last| last.ticket == ticket) {
                    last.answer = answer;
                }
            }
            Done::Views(result) | Done::Connected(result) | Done::Given(result) => self.failed = result.err(),
            Done::Asked(Ok((open, policy))) => {
                self.guard.policy = Some(policy);
                if let Some(Ok(Reached::Up { model: Some(model), .. })) = &self.reached {
                    let role = &self.role;
                    let named = |path: &Path| path.named(model).ok().map(|named| format!("devices.{role}.{named}"));
                    question::place(&mut self.places, &open, named);
                }
            }
            Done::Asked(Err(why)) => self.failed = Some(format!("The questions could not be read: {why}")),
        }
    }

    /// The device's API as now reached. A device that went away ends its streams and keeps the places for its return;
    /// one back with another API forgets what the view kept of the old one.
    fn reach(&mut self, reached: Result<Reached, String>) {
        match &reached {
            Ok(Reached::Up { api, .. }) => {
                if self.served.as_ref().is_some_and(|served| served != api) {
                    self.lives.clear(&mut self.places);
                    self.places.clear();
                }
                self.served = Some(api.clone());
            }
            Ok(Reached::Absent) | Err(_) => {
                self.cancel_asked();
                self.lives.clear(&mut self.places);
                self.walking = false;
            }
        }
        self.reached = Some(reached);
    }
}

/// The last request of a place once `op` with `ticket` was sent, or not.
fn waiting(op: Op, ticket: u64, sent: Result<(), Full>) -> Last {
    match sent {
        Ok(()) => Last { op, answer: Answer::Waiting, ticket },
        Err(Full { .. }) => Last::refused(op, "Not sent: too many requests wait".to_owned()),
    }
}
