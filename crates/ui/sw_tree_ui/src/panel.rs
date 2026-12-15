//! The generic device view's panel: reaches the device of its role as the session's devices and roles change, draws
//! its API's tree, and sends what the tree asks for; never blocks.

use crate::dedicated::{self, Walked};
use crate::level::{self, Draw};
use crate::request::{self, Ask, Done};
use crate::state::{Answer, Indices, Last, Op, Places, Settings};
use crate::watching::Lives;
use egui::{ScrollArea, Ui};
use std::sync::Arc;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::Changes;
use sw_tree::{Api, Flow, Path, Reached, Watch};
use ve_basics::calls::{Feed, Full};
use ve_theme::{Tone, UiExt as _};
use ww_self::ApiBundleOwned;

/// The generic view of the device of one role.
pub struct TreePanel {
    api: Api,
    role: String,
    feed: Feed<Done, Changes>,
    reached: Option<Result<Reached, String>>,
    /// The API the device served when last connected: the places belong to it, kept while the device is away.
    served: Option<String>,
    places: Places,
    lives: Lives,
    /// The ticket of the last request sent; 0 is never one.
    ticket: u64,
    /// "Open all" waits for the arrays on its way.
    walking: bool,
    /// What the last action that failed came to, shown until the next one succeeds.
    failed: Option<String>,
}

impl TreePanel {
    /// The view of the device of `role`, over `api`, the command API behind its gate.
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
            failed: None,
        }
    }

    /// How many streams it watches.
    pub fn watched(&self) -> usize {
        self.lives.len()
    }

    /// A frame of the view with `settings`: reaches the device when its role changed, takes the answers and the
    /// stream items that came, draws, and sends what the drawing asked for.
    pub fn ui(&mut self, ui: &mut Ui, settings: &mut Settings) {
        let (api, role) = (self.api.clone(), self.role.clone());
        for done in self.feed.poll(ui.ctx(), || request::reach(api, role)) {
            self.finish(done);
        }
        self.lives.poll(ui.ctx(), &mut self.places);
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        let Some((named, model)) = self.reached(ui) else { return };
        let mut asks = Vec::new();
        let mut draw = Draw {
            model: &model,
            settings,
            places: &mut self.places,
            lives: &self.lives,
            asks: &mut asks,
            set_open: None,
        };
        crate::header::header(&mut draw, ui, &named, self.walking);
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| level::level(&mut draw, ui, &model.root, &Path::root()));
        if self.walking {
            asks.push(Ask::OpenAll);
        }
        for ask in asks {
            self.ask(ask, &model);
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
                ui.label(format!("No device connected as {}, waiting", self.role))
                    .on_hover_text("The view opens the device by itself once it is connected, on the Devices page or by an agent");
                let connect = ui.button("Reconnect").on_hover_text(format!("Connect the device of {}", self.role));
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
        if self.feed.send(request::connect(self.api.clone(), self.role.clone())).is_err() {
            self.failed = Some("Reconnect was not sent: too many requests wait".to_owned());
        }
    }

    /// The next request's ticket.
    fn next_ticket(&mut self) -> u64 {
        self.ticket = self.ticket.saturating_add(1);
        self.ticket
    }

    fn ask(&mut self, ask: Ask, model: &ApiBundleOwned) {
        let (api, role) = (self.api.clone(), self.role.clone());
        match ask {
            Ask::Indices(path) => {
                if self.feed.send(request::indices(api, role, path.clone())).is_err() {
                    self.places.entry(&path).indices = None;
                }
            }
            Ask::Request { path, op, bytes } => {
                let ticket = self.next_ticket();
                let sent = self.feed.send(request::request(api, role, path.clone(), op, bytes, ticket));
                self.places.entry(&path).last = Some(waiting(op, ticket, sent));
            }
            Ask::Watch { path, args } => {
                let ticket = self.next_ticket();
                let sent = self.feed.send(request::watch(api, role, path.clone(), args, ticket));
                let place = self.places.entry(&path);
                let mut watch = Watch::new();
                if sent.is_err() {
                    watch.set(Flow::Failed("not sent: too many requests wait".to_owned()));
                }
                place.watch = Some(watch);
                place.last = Some(waiting(Op::Call, ticket, sent));
            }
            Ask::Stop(path) => self.lives.stop(&path, &mut self.places),
            Ask::Views(views) => {
                if self.feed.send(request::views(api, role, views)).is_err() {
                    self.failed = Some("The views were not opened: too many requests wait".to_owned());
                }
            }
            Ask::OpenAll => self.walk(model),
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

    fn finish(&mut self, done: Done) {
        match done {
            Done::Reached(reached) => self.reach(reached),
            Done::Indices { path, result } => {
                self.places.entry(&path).indices = Some(result.map_or_else(Indices::Failed, Indices::Known));
            }
            Done::Answer { path, ticket, result } => {
                let place = self.places.entry(&path);
                if let Some(last) = place.last.as_mut().filter(|last| last.ticket == ticket) {
                    last.answer = result.map_or_else(Answer::Failed, Answer::Bytes);
                }
            }
            Done::Opened { path, ticket, result } => self.opened(path, ticket, result),
            Done::Views(result) | Done::Connected(result) => self.failed = result.err(),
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
                self.lives.clear(&mut self.places);
                self.walking = false;
            }
        }
        self.reached = Some(reached);
    }

    fn opened(&mut self, path: Path, ticket: u64, result: Result<(Vec<u8>, wire_weaver::call::ItemStream<Vec<u8>>), String>) {
        let place = self.places.entry(&path);
        let current = place.last.as_ref().is_some_and(|last| last.ticket == ticket);
        let watch = place.watch.get_or_insert_with(Watch::new);
        let opened = match result {
            Ok((opened, items)) => {
                match self.lives.add(path, items) {
                    Ok(()) => watch.set(Flow::Open),
                    Err(why) => watch.set(Flow::Failed(why)),
                }
                Answer::Bytes(opened)
            }
            Err(why) => {
                watch.set(Flow::Failed(why.clone()));
                Answer::Failed(why)
            }
        };
        if current && let Some(last) = place.last.as_mut() {
            last.answer = opened;
        }
    }
}

/// The last request of a place once `op` with `ticket` was sent, or not.
fn waiting(op: Op, ticket: u64, sent: Result<(), Full>) -> Last {
    match sent {
        Ok(()) => Last { op, answer: Answer::Waiting, ticket },
        Err(Full { .. }) => Last::refused(op, "Not sent: too many requests wait".to_owned()),
    }
}
