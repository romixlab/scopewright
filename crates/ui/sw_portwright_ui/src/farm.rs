//! The farm: many dongles as tiles by the computer they sit on, with one row of buttons for all or the picked ones
//! (DEV-35).
//!
//! A dongle whose tile is in view is followed closely; the others tell their state about once a second. A button that
//! acts on several dongles asks first and names them, and then says of each what became of it.

mod ask;
mod head;
mod member;
mod press;
mod run;
mod tile;
mod widget;

pub use widget::{FARM_INFO, FarmWidget};

use ask::{Question, Uses};
use egui::{Context, RichText, Ui, vec2};
use head::Reach;
use member::{Member, Request};
use run::Running;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use sw_api::Caller;
use sw_api::sw_devices_api::{DeviceInfoOwned, HubError};
use sw_api::sw_firmware_api::{DeviceUseOwned, UpdateId};
use sw_api::sw_session_api::ChangeKind;
use sw_device_panels::firmware::{self, Firmwares};
use sw_dfu::{Latest, version_text};
use sw_panels::{Api, Changes, Failed, LaneHost};
use sw_portwright_farm::{Act, Dongle, FARM_MAX, Filter, Host, Listing, Standing, Target};
use tile::Tile;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_device::{Number, PanelButton, sign};
use ve_theme::{Tone, UiExt as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How long after a read that failed the list is read again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// How long after a look for the latest release failed it is looked up again.
const LOOK_AGAIN: Millis<u64> = Millis::new(60_000);
/// The space between two tiles, points.
const GAP: f32 = 10.0;

/// How the farm shows, saved with the layout.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Look {
    filter: Filter,
    is_small: bool,
}

/// What a read or a request came to.
enum Done {
    /// The devices; why there are none to list.
    List(Result<Vec<DeviceInfoOwned>, &'static str>),
    /// The dongle of the key answered.
    Answered(String, Request, Result<(), String>),
    /// The session was asked for the latest release.
    Looked,
    /// What the dongles of these roles, those of the question, record and drive, or why that is not known.
    Used(Vec<String>, Result<Vec<DeviceUseOwned>, String>),
    /// The updates began, or why they did not.
    Began(Result<UpdateId, String>),
    /// A panel was opened, or why it was not.
    Opened(Result<(), String>),
}

/// A dongle as this frame draws it.
struct Row {
    dongle: Dongle,
    standing: Standing,
    /// A newer firmware is there for it.
    is_behind: bool,
}

/// The farm view.
pub(crate) struct Farm {
    api: Api,
    /// What the lanes of the tiles are drawn on.
    lanes: LaneHost,
    feed: Feed<Done, Failed, Changes>,
    /// Why there is no list; `Ok` once there was one.
    read: Option<Result<(), String>>,
    listing: Listing,
    members: BTreeMap<String, Member>,
    picked: BTreeSet<String>,
    look: Look,
    question: Option<Question>,
    running: Option<Running>,
    /// What the session tells of the firmware updates.
    firmwares: Firmwares,
    /// The latest release is not looked up before this time.
    look_due: Millis<u64>,
    /// Why a panel did not open.
    unopened: Option<String>,
}

/// Reads the devices the session lists.
async fn list(caller: Caller) -> Result<Done, Failed> {
    let devices = caller.hub().devices(&caller.cx()).await;
    match devices {
        Ok(devices) => Ok(Done::List(Ok(devices.into_inner()))),
        Err(CallError::Api(HubError::NoHub)) => {
            Ok(Done::List(Err("This session reaches no devices: it was opened without the device list.")))
        }
        Err(error) => Err(error.into()),
    }
}

impl Farm {
    /// The farm on `api`, shown as `look` says, the lanes of its tiles drawn on `lanes`.
    pub fn new(api: Api, look: Look, lanes: LaneHost) -> Self {
        let shows: fn(&ChangeKind) -> bool = |what| matches!(what, ChangeKind::Devices | ChangeKind::Roles);
        // each dongle has one request at a time; the rest is the list, the release and a panel that opens
        let max = usize::try_from(FARM_MAX.get()).unwrap_or(usize::MAX).saturating_add(8);
        Self {
            feed: sw_panels::following(api.clone(), shows).with_commands_max(max),
            firmwares: Firmwares::new(api.clone()),
            look_due: Millis::new(0),
            api,
            lanes,
            read: None,
            listing: Listing::default(),
            members: BTreeMap::new(),
            picked: BTreeSet::new(),
            look,
            question: None,
            running: None,
            unopened: None,
        }
    }

    /// How it shows, to be saved.
    pub fn look(&self) -> Look {
        self.look
    }

    /// How many dongles there are, and how many of them are followed closely.
    pub fn counts(&self) -> (usize, usize) {
        (self.members.len(), self.members.values().filter(|member| member.is_near()).count())
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut Ui) {
        let now = sw_panels::window_time(ui.ctx());
        self.poll(ui.ctx(), now);
        let rows = self.rows();
        self.header(ui, &rows, now);
        self.answers(ui);
        match &self.read {
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, why.as_str());
            }
            None => {
                ui.muted_label("Reading the dongles.");
            }
            Some(Ok(())) if rows.is_empty() => {
                ui.muted_label("No dongle is here. One shows as soon as it is plugged in.");
            }
            Some(Ok(())) => {}
        }
        for group in rows.chunk_by(|a, b| a.dongle.host == b.dongle.host) {
            self.group(ui, group, now);
        }
        let gap = ui.tokens().space.s;
        ui.add_space(gap);
        ui.muted_label("Trouble has a red ground and says its reason. A picked tile has the thin bar of a choice and a paler ground.");
    }

    fn poll(&mut self, ctx: &Context, now: Millis<u64>) {
        let api = self.api.clone();
        for done in self.feed.poll(ctx, || sw_panels::run(&api, Spec::read("farm.devices"), list)) {
            // a request that was lost says no key: it is told below
            if let Ok(done) = done {
                self.take(done, now);
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.read = Some(Err(why));
        }
        if self.feed.commands_waiting() == 0 {
            self.tell_lost(now);
        }
        for dongle in self.listing.in_order() {
            self.members.entry(dongle.key.clone()).or_default().poll((&self.api, &self.lanes), dongle, ctx, now);
        }
        self.firmwares.poll(ctx);
        self.look_up(now);
        self.advance(ctx, now);
    }

    fn take(&mut self, done: Done, now: Millis<u64>) {
        match done {
            Done::List(Ok(devices)) => {
                self.read = Some(Ok(()));
                self.listing.take(devices, now);
                self.prune();
            }
            Done::List(Err(why)) => self.read = Some(Err(why.to_owned())),
            Done::Answered(key, request, result) => self.answered(&key, request, &result, now),
            Done::Looked => {}
            Done::Used(roles, uses) => {
                // an answer about the dongles of an earlier question says nothing of this one
                if let Some(question) = self.question.as_mut().filter(|question| question.is_update_of(&roles)) {
                    question.uses = uses.map_or_else(Uses::Untold, |uses| Uses::told(&uses));
                }
            }
            Done::Began(began) => {
                if let Some(running) = &mut self.running {
                    running.updates_began(began);
                }
            }
            Done::Opened(result) => self.unopened = result.err(),
        }
    }

    /// Leaves out what is known of dongles that are no longer listed.
    fn prune(&mut self) {
        self.members.retain(|key, _| self.listing.get(key).is_some());
        self.picked.retain(|key| self.listing.get(key).is_some());
    }

    /// Has the session look up the latest release while it knows none, where something can write it.
    fn look_up(&mut self, now: Millis<u64>) {
        let is_wanted = self.firmwares.is_read()
            && self.firmwares.cannot().is_none()
            && matches!(self.firmwares.latest(), Latest::Unasked | Latest::Unknown(_));
        if !is_wanted || now < self.look_due || self.listing.in_order().is_empty() {
            return;
        }
        let looked = self.feed.send(|| {
            sw_panels::spawn(&self.api, "farm.latest", |caller| async move {
                // one that fails is asked again after a while
                firmware::check(&caller).await.ok();
                Ok(Done::Looked)
            })
        });
        if looked.is_ok() {
            self.look_due = now.saturating_add(LOOK_AGAIN);
        }
    }

    /// Asks what the dongles of the question before an update record and drive.
    fn ask_uses(&mut self, targets: &[Target]) {
        let roles: Vec<String> = targets.iter().map(|target| target.role.clone()).collect();
        let sent = self.feed.send(|| {
            sw_panels::spawn(&self.api, "farm.uses", |caller| async move {
                let uses = firmware::uses(&caller, roles.clone()).await;
                Ok(Done::Used(roles, uses.map_err(|why| why.to_string())))
            })
        });
        if let (Err(full), Some(question)) = (sent, &mut self.question) {
            question.uses = Uses::Untold(full.to_string());
        }
    }

    fn rows(&self) -> Vec<Row> {
        let latest = self.firmwares.latest();
        let row = |dongle: &Dongle| {
            let member = self.members.get(&dongle.key)?;
            let standing = member.standing(dongle);
            let version = member.glance().firmware.version().filter(|_| standing.is_answering());
            let is_behind = match &latest {
                Latest::Found(latest) => version.is_some_and(|version| latest.is_newer_than(version)),
                Latest::Unasked | Latest::Asked | Latest::Unknown(_) => false,
            };
            Some(Row { dongle: dongle.clone(), standing, is_behind })
        };
        self.listing.in_order().into_iter().filter_map(row).collect()
    }

    fn header(&mut self, ui: &mut Ui, rows: &[Row], now: Millis<u64>) {
        let live = rows.iter().filter(|row| row.standing.is_answering());
        let powers = live.filter_map(|row| self.members.get(&row.dongle.key)?.power().meter.power());
        let powers: Vec<f64> = powers.map(|power| power.to_f64()).collect();
        let sum = Number::watts((!powers.is_empty()).then(|| powers.iter().sum()));
        let reached: Vec<&Row> = match self.picked.is_empty() {
            true => rows.iter().collect(),
            false => rows.iter().filter(|row| self.picked.contains(&row.dongle.key)).collect(),
        };
        let buttons = [Act::Cut, Act::Cycle, Act::Update].map(|act| self.reach(act, &reached));
        let pressed = head::show(ui, rows, sum, &mut self.look, (self.picked.len(), buttons.into()));
        let Some(Reach { act, targets, about: Ok(about) }) = pressed else {
            return;
        };
        let uses = if act == Act::Update { Uses::Asked } else { Uses::told(&[]) };
        let question = Question { act, targets, about, uses, is_shown: false };
        if act != Act::Update && self.is_plain(rows, &question.targets) {
            self.start(question, now);
        } else {
            let targets = question.targets.clone();
            self.question = Some(question);
            if act == Act::Update {
                self.ask_uses(&targets);
            }
        }
    }

    /// Whether a press on `targets` needs no question: it is one dongle, picked, and the filter shows its tile.
    fn is_plain(&self, rows: &[Row], targets: &[Target]) -> bool {
        let [Target { key, .. }] = targets else { return false };
        self.picked.contains(key) && rows.iter().any(|row| row.dongle.key == *key && self.is_shown(row))
    }

    /// The dongles of `rows` that `act` reaches, and what the button says.
    fn reach(&self, act: Act, rows: &[&Row]) -> Reach {
        let takes = |row: &&&Row| {
            let Some(member) = self.members.get(&row.dongle.key) else {
                return false;
            };
            match act {
                Act::Cut => member.holds_switch(&row.standing).is_none() && member.power().is_on(),
                Act::Cycle => member.holds_cycle(&row.standing).is_none(),
                Act::Update => row.is_behind && member.glance().firmware.why_not(self.firmwares.cannot()).is_none(),
            }
        };
        let targets: Vec<Target> = rows.iter().filter(takes).filter_map(|row| Target::of(&row.dongle)).collect();
        let about = match self.why_none(act, rows, targets.is_empty()) {
            Some(why) => Err(why),
            None => Ok(self.about(act, &targets)),
        };
        Reach { act, targets, about }
    }

    /// Why the button of `act` does nothing now.
    fn why_none(&self, act: Act, rows: &[&Row], is_empty: bool) -> Option<String> {
        if self.question.is_some() {
            return Some("The question below waits for its answer.".to_owned());
        }
        if self.running.as_ref().is_some_and(|running| !running.batch.is_over()) {
            return Some("The last press is still under way.".to_owned());
        }
        if act == Act::Update {
            if self.firmwares.is_updating() {
                return Some("A firmware update is under way: wait until it ends.".to_owned());
            }
            let firmwares = rows.iter().filter_map(|row| self.members.get(&row.dongle.key));
            let mut why = firmwares.filter_map(|member| member.glance().firmware.why_not(self.firmwares.cannot()));
            return match (self.firmwares.latest(), is_empty) {
                (_, false) => None,
                (Latest::Found(_), true) => Some(why.next().unwrap_or("None of them can take a newer firmware now.").to_owned()),
                _ => Some(why.next().unwrap_or("The latest release is not known yet.").to_owned()),
            };
        }
        let why = if act == Act::Cut {
            "None of them is on and can be switched."
        } else {
            "None of them is on and can be cycled."
        };
        is_empty.then(|| why.to_owned())
    }

    /// What a press of the button of `act` does to `targets`.
    fn about(&self, act: Act, targets: &[Target]) -> String {
        let who = match targets {
            [one] => one.role.clone(),
            many => ask::dongles(many),
        };
        match (act, self.firmwares.latest()) {
            (Act::Cut, _) => format!("Switches plug VBUS off on {who}, one after the other."),
            (Act::Cycle, _) => {
                let off = Number::secs(Some(f64::from(member::CYCLE_OFF.get()) / 1_000.0));
                format!("Cuts plug VBUS of {who} for {off}, all at the same moment.")
            }
            (Act::Update, Latest::Found(latest)) => {
                let version = version_text(&latest.version);
                format!("Writes firmware {version} to {who}, one after the other. The first that fails stops the rest.")
            }
            (Act::Update, _) => String::new(),
        }
    }

    /// The question before a press, then what became of it, and why a panel did not open.
    fn answers(&mut self, ui: &mut Ui) {
        if let Some(question) = &mut self.question {
            let answer = ask::question(ui, question, |target| run::has_left(&self.listing, &target.key));
            if let Some(go) = answer
                && let Some(question) = self.question.take()
                && go
            {
                self.start(question, sw_panels::window_time(ui.ctx()));
            }
        }
        if let Some(running) = &self.running
            && ask::report(ui, running.batch.act(), running.batch.targets(), |target| running.step(target))
        {
            self.running = None;
        }
        if let Some(why) = &self.unopened {
            ve_theme::props::notice(ui, Tone::Crit, format!("The panel did not open: {why}"));
        }
    }

    /// The dongles of one computer under its name.
    fn group(&mut self, ui: &mut Ui, rows: &[Row], now: Millis<u64>) {
        let Some(first) = rows.first() else { return };
        let shown: Vec<&Row> = rows.iter().filter(|row| self.is_shown(row)).collect();
        let gone = rows.iter().filter(|row| row.dongle.is_gone()).count();
        ui.separator();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            let ink = ui.tokens().colors.text_muted;
            sign::HUB.paint(ui.painter(), rect, ink);
            let (name, where_) = match &first.dongle.host {
                Host::Here => ("This computer", "by USB"),
                Host::Network(name) => (name.as_str(), "over the network"),
            };
            ui.label(RichText::new(name).strong());
            ui.muted_label(where_);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hidden = rows.len() - shown.len();
                if hidden > 0 {
                    ui.muted_label(format!("{hidden} not shown by the filter"));
                }
                let forget = format!("Forget {gone} gone");
                let about = "Takes the tiles of dongles that left away. They come back when they are plugged in again.";
                if gone > 0 && ui.add(PanelButton::new(&forget, about)).clicked() {
                    self.listing.forget(&first.dongle.host);
                    self.prune();
                }
            });
        });
        let size = tile::size(self.look.is_small);
        let columns = ((ui.available_width() + GAP) / (size.x + GAP)).floor().max(1.0) as usize;
        for line in shown.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for row in line {
                    self.tile(ui, row, now);
                }
            });
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
    }

    fn is_shown(&self, row: &Row) -> bool {
        let member = self.members.get(&row.dongle.key);
        member.is_some_and(|member| self.look.filter.passes(&row.standing, member.power(), row.is_behind))
    }

    fn tile(&mut self, ui: &mut Ui, row: &Row, now: Millis<u64>) {
        let key = &row.dongle.key;
        let size = tile::size(self.look.is_small);
        let is_visible = ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, size));
        // forgotten in this frame
        let Some(member) = self.members.get_mut(key) else { return };
        if !is_visible {
            ui.allocate_space(size);
            return;
        }
        if !member.is_near() {
            ui.ctx().request_repaint();
        }
        member.is_seen(now);
        let newer = match self.firmwares.latest() {
            Latest::Found(latest) if row.is_behind => Some(version_text(&latest.version)),
            _ => None,
        };
        let tile = Tile {
            dongle: &row.dongle,
            member,
            lanes: &self.lanes,
            standing: &row.standing,
            newer: newer.as_deref(),
            is_picked: self.picked.contains(key),
            is_small: self.look.is_small,
            now,
        };
        let asked = tile.show(ui);
        if row.dongle.is_gone() {
            // its word counts the seconds
            ui.ctx().request_repaint_after(Millis::<u64>::new(1_000).into());
        }
        if asked.is_toggled && !self.picked.remove(key) {
            self.picked.insert(key.clone());
        }
        if asked.opens_panel {
            self.open(row, "portwright-power", "");
        }
        if asked.opens_console {
            self.open(row, "uart-terminal", "uart[0]");
        }
        if let Some(request) = asked.request {
            self.send(key, request, now);
        }
    }

    /// Opens the widget of `kind` on the dongle of `row`, at `path` of its API.
    fn open(&mut self, row: &Row, kind: &'static str, path: &'static str) {
        let role = row.dongle.role.clone().and_then(|role| MaxLen::new(role).ok());
        let Some(role) = role.map(sw_api::sw_api_types::RoleOwned) else {
            self.unopened = Some(format!("{} has no role yet.", row.dongle.name()));
            return;
        };
        let sent = self.feed.send(|| {
            sw_panels::spawn(&self.api, "farm.open", move |caller| async move {
                Ok(Done::Opened(sw_panels::open_widget(&caller, kind, role, path).await))
            })
        });
        self.unopened = sent.err().map(|full| full.to_string());
    }
}
