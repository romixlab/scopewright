//! One dongle as a tile: what it does in a glance, its switch and its power cycle in place.

use super::member::{CYCLE_OFF, Member, Request};
use egui::accesskit::{Role, Toggled};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use std::sync::Arc;
use std::time::Duration;
use sw_dfu::version_text;
use sw_lane_ui::PanelLane;
use sw_live::LiveItem;
use sw_panels::LaneHost;
use sw_portwright_farm::{Dongle, Host, Presence, Standing};
use ve_dash::{Status, StatusLight};
use ve_device::{Number, PanelButton, State, WordSwitch, sign};
use ve_theme::{Tip, Tokens, UiExt as _, number_font};
use ww_si::Millis;

/// The size of a tile, and of a small one.
const LARGE: Vec2 = vec2(204.0, 156.0);
const SMALL: Vec2 = vec2(204.0, 58.0);
/// The height of its controls.
const CONTROL: f32 = 24.0;
/// The height of its lane: the highest value stands over the lowest beside the graph.
const LANE: f32 = 30.0;
/// The least current the top of its lane reaches, in amperes, so that the noise of an idle device draws no mountains.
const REACH: f64 = 0.01;
/// The property its lane draws the current of.
const READING: &str = "meter.reading";

/// The size of a tile that is `small` or not.
pub(super) fn size(small: bool) -> Vec2 {
    if small { SMALL } else { LARGE }
}

/// What a tile draws.
pub(super) struct Tile<'a> {
    pub dongle: &'a Dongle,
    pub member: &'a Member,
    /// What its lane is drawn on.
    pub lanes: &'a LaneHost,
    pub standing: &'a Standing,
    /// The version of a newer firmware that is there for it.
    pub newer: Option<&'a str>,
    pub is_picked: bool,
    pub is_small: bool,
    pub now: Millis<u64>,
}

/// What a person asked of a tile.
#[derive(Default)]
pub(super) struct Asked {
    /// To be picked, or not any more.
    pub is_toggled: bool,
    /// Its power panel.
    pub opens_panel: bool,
    /// Its console.
    pub opens_console: bool,
    /// Something of the dongle itself.
    pub request: Option<Request>,
}

/// The inks of a tile.
struct Look {
    t: Arc<Tokens>,
    /// The name and the values: quieter for a dongle that is not there.
    ink: Color32,
    /// The word on the right, and the light.
    tone: Status,
    tone_ink: Color32,
}

impl Tile<'_> {
    /// Draws it at the cursor.
    pub fn show(&self, ui: &mut Ui) -> Asked {
        let size = size(self.is_small);
        let (_, rect) = ui.allocate_space(size);
        let id = ui.scope_id().with(("tile", &self.dongle.key));
        let response = ui.interact(rect, id, Sense::click());
        let look = self.look(ui);
        self.paint(ui, &look, rect, &response);
        let mut asked = Asked {
            is_toggled: response.clicked(),
            opens_panel: response.double_clicked(),
            ..Asked::default()
        };
        self.describe(ui, &response);
        // its place is taken above: a scope would take it again, by what is in it
        let mut inner = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        if !self.is_small {
            asked.opens_panel |= self.lane(&mut inner, rect);
            asked.opens_console = self.console(&mut inner, &look, rect);
        }
        asked.request = self.controls(&mut inner, rect);
        // after its controls: egui shows one tooltip at a time, the first, and each control has its own
        response.on_hover_ui(|ui| self.tooltip(ui));
        asked
    }

    fn look(&self, ui: &mut Ui) -> Look {
        let t = ui.tokens();
        let tone = match self.standing {
            Standing::Live if self.newer.is_some() => Status::Warn,
            Standing::Live => Status::Good,
            Standing::Reading => Status::Info,
            Standing::Old => Status::Warn,
            Standing::Tripped(_) | Standing::Fault | Standing::Failed(_) | Standing::Gone => Status::Crit,
            Standing::Unconnected | Standing::Busy(_) => Status::Off,
        };
        let ink = if self.standing.is_answering() {
            t.colors.text
        } else {
            t.colors.text_muted
        };
        Look { ink, tone, tone_ink: tone_ink(&t, tone), t }
    }

    /// The word on the right of its name.
    fn word(&self) -> String {
        match (self.standing, &self.dongle.presence) {
            (Standing::Gone, Presence::Gone(since)) => {
                let gone = Duration::from(self.now.saturating_sub(*since)).as_secs();
                match gone {
                    0..60 => format!("gone {gone} s"),
                    60..3_600 => format!("gone {} min", gone / 60),
                    _ => format!("gone {} h", gone / 3_600),
                }
            }
            (Standing::Live, _) if self.newer.is_some() => "update".to_owned(),
            (standing, _) => standing.word().to_owned(),
        }
    }

    fn paint(&self, ui: &Ui, look: &Look, rect: Rect, response: &Response) {
        let (painter, c) = (ui.painter(), &look.t.colors);
        let ground = if look.tone == Status::Crit {
            c.status.error.soft
        } else {
            c.surface
        };
        let edge = match (self.is_picked, response.has_focus()) {
            (_, true) => c.focus,
            (true, _) => c.text_muted,
            (false, _) if response.hovered() => c.line_strong,
            (false, _) => c.line,
        };
        painter.rect(rect, 5.0, ground, Stroke::NONE, StrokeKind::Inside);
        if self.is_picked {
            painter.rect_filled(rect, 5.0, c.wash);
            let bar = Rect::from_min_max(pos2(rect.left() + 4.0, rect.bottom() - 2.0), pos2(rect.right() - 4.0, rect.bottom()));
            painter.rect_filled(bar, 0.0, c.red);
        }
        painter.rect_stroke(rect, 5.0, Stroke::new(look.t.stroke.thin, edge), StrokeKind::Inside);
        let own = sw_device_panels::role_colour(self.dongle.role.as_deref().unwrap_or(""), &look.t);
        let own = own.filter(|_| self.standing.is_answering()).unwrap_or(c.text_muted);
        painter.rect_filled(Rect::from_min_size(rect.min + vec2(10.0, 9.0), vec2(3.0, 14.0)), 1.0, own);
        self.paint_top(painter, look, rect);
        self.paint_current(ui, look, rect);
    }

    /// The name, the word and the light.
    fn paint_top(&self, painter: &Painter, look: &Look, rect: Rect) {
        let mut light = StatusLight::dot_only(look.tone).theme(ve_dash::Theme::from_tokens(&look.t));
        if *self.standing == Standing::Reading {
            light = light.share(None);
        }
        light.paint_at(painter, rect.right_top() + vec2(-14.0, 16.0));
        let word = painter.layout_no_wrap(self.word(), caption_mono(&look.t), look.tone_ink);
        let word_left = rect.right() - 24.0 - word.size().x;
        painter.galley(pos2(word_left, rect.top() + 16.0 - word.size().y / 2.0), word, look.tone_ink);
        let name = one_line(self.dongle.name(), look.t.type_scale.monospace.font_id(), look.ink, word_left - rect.left() - 25.0);
        let name = painter.layout_job(name);
        let at = pos2(rect.left() + 19.0, rect.top() + 16.0 - name.size().y / 2.0);
        // drawn twice, half a point apart: the monospace face has no bold cut
        painter.galley(at + vec2(0.5, 0.0), Arc::clone(&name), look.ink);
        painter.galley(at, name, look.ink);
    }

    fn paint_current(&self, ui: &Ui, look: &Look, rect: Rect) {
        let reading = self.member.power().meter.reading.as_ref().filter(|_| *self.standing != Standing::Old);
        let current = Number::amps(reading.map(|reading| reading.current.to_f64()));
        let current = current.written(ui, ui.scope_id().with(("current", &self.dongle.key)));
        let y = rect.top() + 41.0;
        let digits = current.digits();
        ui.painter()
            .text(pos2(rect.left() + 62.0, y), Align2::RIGHT_CENTER, digits, number_font(ui.ctx(), 13.0), look.ink);
        let unit = (look.t.type_scale.caption.font_id(), look.t.colors.text_muted);
        ui.painter().text(pos2(rect.left() + 67.0, y), Align2::LEFT_CENTER, current.unit(), unit.0, unit.1);
    }

    /// The current of the last seconds as a small lane; answers whether a double click on it opens the power panel. A
    /// single click is the lane's own.
    fn lane(&self, ui: &mut Ui, rect: Rect) -> bool {
        // a dongle without a role was never connected: it has no value to draw
        let Some(role) = &self.dongle.role else { return false };
        let place = Rect::from_min_size(rect.min + vec2(8.0, 54.0), vec2(rect.width() - 16.0, LANE));
        let item = LiveItem { role: role.clone(), name: READING.to_owned() };
        let refused = self.why_no_lane();
        let lane = PanelLane::new(role, &item)
            .field("current")
            .reach(Some(REACH))
            .size(place.size())
            .refused(refused.as_deref());
        // an id of its own, so the lane is the same one wherever its tile moves
        let own = UiBuilder::new().scope_id(ui.scope_id().with("lane")).max_rect(place);
        ui.scope_builder(own, |ui| lane.show(ui, self.lanes)).inner.response.double_clicked()
    }

    /// Why its lane has nothing to draw; `None` while it has values, or they are on their way.
    fn why_no_lane(&self) -> Option<String> {
        match self.standing {
            Standing::Old => Some(self.standing.reason()),
            Standing::Unconnected | Standing::Busy(_) | Standing::Failed(_) => {
                self.member.power().meter.reading.is_none().then(|| self.standing.reason())
            }
            Standing::Reading | Standing::Live | Standing::Tripped(_) | Standing::Fault | Standing::Gone => {
                let lacks = self.member.device().is_some_and(|device| !device.has(READING));
                lacks.then(|| "This firmware does not have it.".to_owned())
            }
        }
    }

    /// The last line of its console; answers whether a click opens the console.
    fn console(&self, ui: &mut Ui, look: &Look, rect: Rect) -> bool {
        let place = Rect::from_min_size(rect.min + vec2(8.0, 92.0), vec2(rect.width() - 16.0, 22.0));
        let c = &look.t.colors;
        let line = self.member.glance().console.line();
        let is_open = self.standing.is_answering();
        let sense = if is_open { Sense::click() } else { Sense::hover() };
        let response = ui.interact(place, ui.scope_id().with("console"), sense);
        let ground = if ui.visuals().dark_mode { c.bg } else { c.surface_raised };
        let edge = if response.has_focus() { c.focus } else { c.line };
        ui.painter().rect(place, 2.0, ground, Stroke::new(look.t.stroke.thin, edge), StrokeKind::Inside);
        let ink = match &line {
            None => c.text_muted,
            Some(_) if !is_open => c.text_muted,
            Some(line) if line.contains("FAULT") => c.crit,
            Some(_) => c.text,
        };
        let shown = line.as_deref().unwrap_or("no console");
        let text = ui.painter().layout_job(one_line(shown, caption_mono(&look.t), ink, place.width() - 12.0));
        ui.painter().galley(pos2(place.left() + 6.0, place.center().y - text.size().y / 2.0), text, ink);
        let name = format!("Console of {}", self.dongle.name());
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(Role::Button);
            node.set_label(name.as_str());
            node.set_value(shown);
            if !is_open {
                node.set_disabled();
            }
        });
        let clicked = response.clicked();
        let foot = if is_open {
            "The last line. A click opens the console with all of them.".to_owned()
        } else {
            self.standing.reason()
        };
        Tip::new("Console")
            .text(line.as_deref().unwrap_or("No line has come from its console yet."))
            .foot(Some(foot))
            .show(response);
        clicked
    }

    /// The switch and the power cycle, or how the dongle is connected.
    fn controls(&self, ui: &mut Ui, rect: Rect) -> Option<Request> {
        let y = rect.top() + if self.is_small { 28.0 } else { 122.0 };
        if *self.standing == Standing::Unconnected {
            let width = if self.is_small { 104.0 } else { rect.width() - 16.0 };
            let place = Rect::from_min_size(pos2(rect.right() - 8.0 - width, y), vec2(width, CONTROL));
            return self.connect(ui, place);
        }
        let (switch, cycle) = if self.is_small {
            (pos2(rect.right() - 104.0, y), vec2(26.0, CONTROL))
        } else {
            (pos2(rect.left() + 8.0, y), vec2(rect.width() - 118.0, CONTROL))
        };
        let switch = Rect::from_min_size(switch, vec2(if self.is_small { 66.0 } else { 96.0 }, CONTROL));
        let cycle = Rect::from_min_size(pos2(rect.right() - 8.0 - cycle.x, y), cycle);
        let switched = self.switch(ui, switch);
        let cycled = self.cycle(ui, cycle).then_some(Request::Cycle);
        switched.or(cycled)
    }

    fn connect(&self, ui: &mut Ui, place: Rect) -> Option<Request> {
        let state = match (self.member.request(), &self.dongle.role) {
            (Some(_), _) => State::busy("asked"),
            (None, None) => State::not_now("It has no role yet: give it one in Devices."),
            (None, Some(_)) => State::Ready,
        };
        let about = format!("Connects {} to this session.", self.dongle.name());
        let button = PanelButton::new("Connect", &about).width(place.width()).state(state);
        ui.put(place, button).clicked().then_some(Request::Connect)
    }

    fn switch(&self, ui: &mut Ui, place: Rect) -> Option<Request> {
        let name = format!("VBUS of {}", self.dongle.name());
        let power = self.member.power();
        let is_known = !matches!(self.standing, Standing::Old | Standing::Reading | Standing::Busy(_));
        let on = power.vbus.filter(|_| is_known).map(|_| power.is_on());
        let state = self.switch_state(on.is_some());
        let switch = WordSwitch::new(&name, "Power to the device.", on).width(place.width()).state(state);
        let asked = ui.scope_builder(UiBuilder::new().id_salt("switch").max_rect(place), |ui| switch.show(ui));
        if *self.standing == Standing::Gone {
            // the switch greys its last state, the row shows it off as the cycle beside it
            let t = ui.tokens();
            let label = Rect::from_min_size(place.min, vec2(place.width().min(48.0), place.height()));
            ve_theme::paint_disabled_hatch(ui.painter(), &t, place, t.radius.m, &[label]);
        }
        asked.inner.wanted.map(Request::Switch)
    }

    /// What the switch says beside its position, which `is_known` or not.
    fn switch_state(&self, is_known: bool) -> State {
        if let Some(cycling) = self.member.cycling(self.now, self.is_small) {
            return cycling;
        }
        if let Some(Request::Switch(on)) = self.member.request() {
            return State::switching(on);
        }
        if let Some(why) = self.member.holds_switch(self.standing) {
            return match self.standing {
                Standing::Gone => State::gone(why),
                _ if is_known => State::not_now(why),
                _ => State::unread(why),
            };
        }
        if let Some(why) = self.member.refused() {
            return State::refused(why);
        }
        match self.standing {
            Standing::Tripped(_) => State::trouble(if self.is_small { "trip" } else { "tripped" }, self.standing.reason()),
            Standing::Fault => State::trouble("fault", self.standing.reason()),
            _ => State::Ready,
        }
    }

    /// The button that cuts the plug for a moment: a dip and for how long.
    fn cycle(&self, ui: &mut Ui, place: Rect) -> bool {
        let request = self.member.request();
        let is_running = request == Some(Request::Cycle);
        let why = self.member.holds_cycle(self.standing).filter(|_| !is_running);
        let is_ready = why.is_none() && request.is_none();
        let sense = if is_ready { Sense::click() } else { Sense::hover() };
        let response = ui.interact(place, ui.scope_id().with("cycle"), sense);
        let off = Number::secs(Some(f64::from(CYCLE_OFF.get()) / 1_000.0)).to_string();
        self.paint_cycle(ui, &response, (is_running, why.is_some()), &off);
        let name = format!("Cycle {}", self.dongle.name());
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(Role::Button);
            node.set_label(name.as_str());
            if let Some(why) = &why {
                node.set_disabled();
                node.set_description(why.as_str());
            }
        });
        let clicked = is_ready && response.clicked();
        Tip::new(name).text(format!("Cuts plug VBUS for {off}.")).off_because(why).show(response);
        clicked
    }

    /// Draws the button of the cycle, which cuts the plug for `off`, as it `is_running` or `is_held` back.
    fn paint_cycle(&self, ui: &mut Ui, response: &Response, (is_running, is_held): (bool, bool), off: &str) {
        let (t, place) = (ui.tokens(), response.rect);
        let c = &t.colors;
        let (ground, edge, ink) = if is_running {
            (c.status.info.soft, c.status.info.solid, c.status.info.solid)
        } else if is_held {
            (Color32::TRANSPARENT, c.line, c.text_muted)
        } else if response.has_focus() {
            (c.surface_raised, c.focus, c.text)
        } else {
            (if response.hovered() { c.hover } else { c.surface_raised }, c.line_strong, c.text)
        };
        let painter = ui.painter();
        painter.rect(place, t.radius.m, ground, Stroke::new(t.stroke.thin, edge), StrokeKind::Inside);
        let at = if self.is_small { place.width() / 2.0 } else { 15.0 };
        let picture = Rect::from_center_size(pos2(place.left() + at, place.center().y), Vec2::splat(16.0));
        let mut labels = vec![picture];
        if !self.is_small {
            let text = painter.layout_no_wrap(off.to_owned(), caption_mono(&t), ink);
            let text_at = pos2(place.right() - 7.0 - text.size().x, place.center().y - text.size().y / 2.0);
            labels.push(Rect::from_min_size(text_at, text.size()));
            painter.galley(text_at, text, ink);
        }
        if is_held {
            ve_theme::paint_disabled_hatch(painter, &t, place, t.radius.m, &labels);
        }
        sign::CYCLE.paint(painter, picture, ink);
    }

    /// The tile for one who does not see it.
    fn describe(&self, ui: &Ui, response: &Response) {
        let word = match self.word() {
            word if word.is_empty() => "live".to_owned(),
            word => word,
        };
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(Role::CheckBox);
            node.set_label(self.dongle.name());
            node.set_value(word);
            node.set_toggled(if self.is_picked { Toggled::True } else { Toggled::False });
            node.set_description(self.standing.reason());
        });
    }

    fn tooltip(&self, ui: &mut Ui) {
        ui.strong(self.dongle.name());
        ui.label(format!("Serial number {}.", self.dongle.serial));
        let host = match &self.dongle.host {
            Host::Here => "this computer",
            Host::Network(name) => name.as_str(),
        };
        let firmware = self.member.glance().firmware.version().map(version_text);
        let firmware = firmware.map(|version| format!(", firmware {version}")).unwrap_or_default();
        ui.label(format!("On {host}, {}{firmware}.", self.dongle.location));
        let reason = self.standing.reason();
        if !reason.is_empty() {
            ui.label(reason);
        }
        if let Some(newer) = self.newer {
            ui.label(format!("Firmware {newer} is there."));
        }
        if let Some(why) = self.member.refused() {
            ui.label(format!("The last request was refused: {why}"));
        }
        ui.label("A click picks it, a double click opens its power panel.");
    }
}

/// The font of a word or a line in digits' width: as small as a caption.
fn caption_mono(t: &Tokens) -> FontId {
    FontId::monospace(t.type_scale.caption.size)
}

/// The ink of a word in `tone`.
pub(super) fn tone_ink(t: &Tokens, tone: Status) -> Color32 {
    let c = &t.colors;
    match tone {
        Status::Good => c.good,
        Status::Warn => c.warn,
        Status::Crit => c.crit,
        Status::Info => c.status.info.solid,
        Status::Off => c.text_muted,
    }
}

/// `text` on one line of at most `width` points, cut with an ellipsis.
fn one_line(text: &str, font: FontId, ink: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    job
}
