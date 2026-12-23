//! The toasts of a window: a short notice when something happens in a take while the person looks elsewhere.
//!
//! They follow every sound role's take over the card's API, so they show with the panel's tab hidden or closed. One
//! that tells a fault goes after a while; one that tells a recording ended stays until it is closed.

use egui::{Align2, Area, Frame, Id, Margin, Order, RichText, Stroke, Ui, vec2};
use exact_units::Millis;
use std::time::Duration;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WidgetSourceOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_audio_in::take::Told;
use sw_audio_in::watch::{self, Taking, Watch};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

use crate::widget::AUDIO_INPUT;

/// How often the takes are read while none runs: a recording any client starts is seen within it.
const REREAD: Millis<u32> = Millis::new(2_000);

/// How often they are read while one runs.
const LIVE: Millis<u32> = Millis::new(250);

/// How long a toast stays that tells something a recording goes on after, in seconds of egui's time.
const STAYS: f64 = 12.0;

/// Most toasts kept: past it the oldest go, and the take's strip still marks what they told.
const TOASTS_MAX: usize = 32;

/// Width of the bar at a toast's left in the tone of what it tells, in points.
const BAR_WIDTH: f32 = 3.0;

/// A toast: what happened in the take of a role.
#[derive(Debug, Clone, PartialEq)]
struct Toast {
    number: u64,
    role: String,
    told: Told,
    /// The egui time it goes at; `None` for one that stays until it is closed.
    until: Option<f64>,
}

/// The role's name with what its card said of its take, or why it did not.
type Read = Vec<(String, Result<Option<Taking>, String>)>;

/// The toasts of the takes of every sound role of a session.
pub struct TakeToasts {
    api: Api,
    roles: Feed<Result<Vec<String>, String>, Failed, Changes>,
    takes: Feed<Read, Failed, Changes>,
    /// The roles with a sound endpoint, as last read.
    listed: Vec<String>,
    watch: Watch,
    toasts: Vec<Toast>,
    raised: u64,
    /// The call that opens a role's panel, until it answers.
    opening: Option<Promise<Result<(), String>, Failed>>,
}

impl TakeToasts {
    /// The toasts of the takes of `api`'s session, from the first frame on.
    pub fn new(api: Api) -> Self {
        Self {
            roles: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles)),
            takes: sw_panels::following(api.clone(), |kind| *kind == ChangeKind::Capture),
            api,
            listed: Vec::new(),
            watch: Watch::default(),
            toasts: Vec::new(),
            raised: 0,
            opening: None,
        }
    }

    /// Takes the reads that came and raises a toast for each thing that happened; never blocks. Why the panel asked for
    /// with [`Self::open`] did not open, once.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        self.poll_takes(ctx);
        self.expire(ctx);
        let answer = self.opening.as_mut()?.take()?;
        self.opening = None;
        match answer {
            Ok(Ok(())) => None,
            Ok(Err(why)) => Some(format!("The input's panel did not open: {why}")),
            Err(failure) => Some(format!("The input's panel did not open: {failure}")),
        }
    }

    /// Opens the panel of `role` in the current layout, as an agent would.
    pub fn open(&mut self, role: &str) {
        let role = role.to_owned();
        self.opening = Some(sw_panels::spawn(&self.api, "audio-input.open", move |api| sw_panels::answered(open(api, role))));
    }

    /// Reads the roles and their takes when they are due.
    fn poll_takes(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        let roles = |api| sw_panels::answered(watch::roles(api));
        for read in self.roles.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.roles"), roles)) {
            // a list that did not come leaves the last one; the panel and the Devices tool tell why
            if let Ok(Ok(listed)) = read {
                self.listed = listed;
                self.takes.read_within(ctx, Duration::ZERO);
            }
        }
        let mut asked = self.listed.clone();
        asked.extend(self.watch.running().filter(|role| !self.listed.contains(role)).cloned());
        let takes = move |api: sw_api::Caller| {
            let asked = asked.clone();
            sw_panels::answered(async move {
                let mut read = Read::new();
                for role in asked {
                    read.push((role.clone(), watch::taking(api.clone(), role).await));
                }
                read
            })
        };
        for read in self.takes.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.takes"), takes)) {
            if let Ok(read) = read {
                self.read(ctx, read);
            }
        }
    }

    /// Takes the toasts away whose time is over, and wakes the window for the next one.
    fn expire(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        self.toasts.retain(|toast| toast.until.is_none_or(|until| until > now));
        let next = self.toasts.iter().filter_map(|toast| toast.until).reduce(f64::min);
        if let Some(next) = next {
            ctx.request_repaint_after(Duration::try_from_secs_f64(next - now).unwrap_or(LIVE.into()));
        }
    }

    /// Raises a toast for each thing new in `read`, and asks for the next read.
    fn read(&mut self, ctx: &egui::Context, read: Read) {
        let now = ctx.input(|input| input.time);
        for (role, taking) in read {
            // a card that refused once is read again; the panel tells why
            let Ok(taking) = taking else { continue };
            for told in self.watch.read(&role, taking.as_ref()) {
                let until = (!told.ended).then_some(now + STAYS);
                self.raised += 1;
                self.toasts.push(Toast { number: self.raised, role: role.clone(), told, until });
            }
        }
        let over = self.toasts.len().saturating_sub(TOASTS_MAX);
        self.toasts.drain(..over);
        let next = if self.watch.running().next().is_some() { LIVE } else { REREAD };
        self.takes.read_within(ctx, next.into());
    }

    /// Draws the toasts over the window's bottom left, the newest lowest; the role whose panel the person asked for.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.toasts.is_empty() {
            return None;
        }
        let t = Tokens::of(ctx, ctx.theme());
        let mut asked = None;
        let mut closed = None;
        let offset = vec2(t.chrome.rail_width + t.space.l, -(t.chrome.bottom_bar + t.space.l));
        let area = Area::new(Id::new("audio-input-toasts")).order(Order::Foreground);
        area.anchor(Align2::LEFT_BOTTOM, offset).show(ctx, |ui| {
            ui.set_width(t.chrome.toast_width);
            ui.spacing_mut().item_spacing.y = t.chrome.toast_gap;
            let older = self.toasts.len().saturating_sub(usize::from(t.chrome.toast_max));
            let (older, newest) = self.toasts.split_at(older);
            if !older.is_empty() {
                let count = format!("{} older", older.len());
                let (header, _) = ve_basics::fold_rest(ui, "audio-input-older-toasts", count.as_str(), |ui| {
                    for toast in older {
                        draw(ui, &t, toast, &mut asked, &mut closed);
                    }
                });
                Tip::new(count).text("What happened in the takes before: click to show or hide it").show(header);
            }
            for toast in newest {
                draw(ui, &t, toast, &mut asked, &mut closed);
            }
        });
        self.toasts.retain(|toast| Some(toast.number) != closed);
        asked
    }
}

/// Opens the panel of `role` through `layouts.open_widget`.
async fn open(api: sw_api::Caller, role: String) -> Result<(), String> {
    let long = |what: &str| format!("{what} is too long");
    let kind = MaxLen::new(AUDIO_INPUT.to_owned()).map_err(|_too_long| long("the kind"))?;
    let role = RoleOwned(MaxLen::new(role).map_err(|_too_long| long("the role"))?);
    let path = MaxLen::new(String::new()).map_err(|_too_long| long("the path"))?;
    let source = Some(WidgetSourceOwned::Device(SourceRefOwned { role, path }));
    let opened = api.layouts().open_widget(&api.cx(), kind, source, None).await;
    opened.map(|_widget| ()).map_err(|e| e.to_string())
}

/// Draws `toast`; a click on its link names its role in `asked`, one on its cross its number in `closed`.
fn draw(ui: &mut Ui, t: &Tokens, toast: &Toast, asked: &mut Option<String>, closed: &mut Option<u64>) {
    let tone = if toast.told.ended { Tone::Crit } else { Tone::Warn };
    let frame = Frame::new()
        .fill(t.colors.surface_raised)
        .stroke(Stroke::new(t.stroke.thin, t.colors.line_strong))
        .corner_radius(t.radius.s)
        .inner_margin(Margin::symmetric(t.space.l as i8, t.space.m as i8));
    let drawn = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.space.xs;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}: {}", toast.role, toast.told.what)).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close =
                    ActionButton::icon(ph::X, format!("Close the notice of {}", toast.role), "Closes this notice; the take keeps its mark");
                if ui.add(close).clicked() {
                    *closed = Some(toast.number);
                }
            });
        });
        ui.horizontal(|ui| {
            ui.muted_label(toast.told.place.as_str());
            let name = format!("Show in {}", toast.role);
            let link = ui.link(name.as_str());
            let tip = Tip::new(name).text("Shows the panel of this input, with the take and its marks");
            if tip.show(link).clicked() {
                *asked = Some(toast.role.clone());
                *closed = Some(toast.number);
            }
        });
    });
    let rect = drawn.response.rect;
    let bar = egui::Rect::from_min_size(rect.min, vec2(BAR_WIDTH, rect.height()));
    ui.painter().rect_filled(bar, 0.0, tone.color(t));
}
