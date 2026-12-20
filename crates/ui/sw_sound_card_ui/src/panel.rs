//! The view's panel: reaches the card as the session's devices and roles change and reads it again every few
//! seconds, so what it says (gain, mute, held, privacy, the same device's output, what a recording told) shows before
//! and while it records; sets its format and the setup of its inputs. Never blocks.

use crate::form;
use crate::request::{self, Card, Done, Reach};
use egui::{Button, Ui, WidgetType};
use eventfull_audio_in::{Format, NoticeOwned, SetupOwned};
use std::future::Future;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tone, UiExt as _};
use ww_si::Millis;

/// How often the card is read again while the view shows: what it says can change at any time.
const REREAD: Millis<u64> = Millis::new(2_000);

/// The request that waits for its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Format,
    Setup,
}

/// The view of the sound card of one role.
pub struct SoundCardPanel {
    api: Api,
    role: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reach, String>>,
    /// The format in the form.
    format: Option<Format>,
    /// The setup in the form.
    setup: SetupOwned,
    /// Whether the person changed the form since the card was read: a read then leaves it as it is.
    edited: bool,
    waiting: Option<Waiting>,
    /// What the last request came to: done, or why it failed.
    last: Option<Result<String, String>>,
}

impl SoundCardPanel {
    /// The view of the card of `role` over `api`, the command API behind its gate.
    pub fn new(api: Api, role: String) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self {
            api,
            role,
            feed,
            reached: None,
            format: None,
            setup: SetupOwned::default(),
            edited: false,
            waiting: None,
            last: None,
        }
    }

    /// The format the card asks for, as last read.
    pub fn format_set(&self) -> Option<Format> {
        self.card().and_then(|card| card.format)
    }

    /// How many notices the card gave at the last read.
    pub fn notices(&self) -> usize {
        self.card().map_or(0, |card| card.notices.len())
    }

    fn card(&self) -> Option<&Card> {
        match &self.reached {
            Some(Ok(Reach::Up(card))) => Some(card),
            _ => None,
        }
    }

    /// A frame: takes the answers that came, draws the card, its notices and the forms, and sends what the person
    /// asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let (api, role) = (&self.api, self.role.clone());
        let load = move |api| sw_panels::answered(request::load(api, role.clone()));
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("sound-card.load"), load)) {
            self.finish(ui.ctx(), done);
        }
        if self.feed.commands_waiting() == 0 {
            self.waiting = None;
        }
        let Some(card) = card_state(ui, self.reached.as_ref(), &self.role).cloned() else {
            return;
        };
        header(ui, &card);
        notices(ui, &card.notices);
        ui.separator();
        self.format_bar(ui, &card);
        ui.separator();
        self.setup_form(ui, &card);
        sw_panels::outcome(ui, self.last.as_ref());
    }

    fn format_bar(&mut self, ui: &mut Ui, card: &Card) {
        ui.horizontal_wrapped(|ui| {
            ui.muted_label("format").on_hover_text("The format a recording of this card asks for");
            let before = self.format;
            form::format(ui, &mut self.format, &card.probe.formats);
            self.edited |= before != self.format;
            let same = self.format == card.format;
            let set = ui.add_enabled(!same && self.waiting.is_none(), Button::new("Set format"));
            form::name(&set, WidgetType::Button, "Set format");
            let set = set
                .on_hover_text("Asks the card for this format at the next recording")
                .on_disabled_hover_text(if same {
                    "The card asks for this format already"
                } else {
                    "A request waits for its answer"
                });
            if set.clicked() {
                let (role, format) = (self.role.clone(), self.format);
                self.send(Waiting::Format, "sound-card.format", |api| request::set_format(api, role, format));
            }
        });
    }

    fn setup_form(&mut self, ui: &mut Ui, card: &Card) {
        ui.strong("Setup on the hardware").on_hover_text(
            "How the inputs are set on the card itself, which no driver reports: each recording keeps it with its \
             source",
        );
        let names = channel_names(card, self.format);
        let before = form::padded(&self.setup, names.len());
        form::setup(ui, &mut self.setup, &names);
        self.edited |= before != self.setup;
        let same = self.setup == form::padded(&card.setup, names.len());
        let save = ui.add_enabled(!same && self.waiting.is_none(), Button::new("Save setup"));
        form::name(&save, WidgetType::Button, "Save setup");
        let save = save
            .on_hover_text("Keeps this setup on the card for the recordings to come")
            .on_disabled_hover_text(if same {
                "The card keeps this setup already"
            } else {
                "A request waits for its answer"
            });
        if save.clicked() {
            let (role, setup) = (self.role.clone(), self.setup.clone());
            self.send(Waiting::Setup, "sound-card.setup", |api| request::set_setup(api, role, setup));
        }
    }

    /// Sends the request `make` makes, `name`, once; `waiting` until it answers.
    fn send<F>(&mut self, waiting: Waiting, name: &'static str, make: impl FnOnce(Caller) -> F)
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = &self.api;
        match self.feed.send(|| sw_panels::spawn(api, name, |caller| sw_panels::answered(make(caller)))) {
            Ok(()) => self.waiting = Some(waiting),
            Err(_full) => self.last = Some(Err("Not sent: too many requests wait".to_owned())),
        }
    }

    fn finish(&mut self, ctx: &egui::Context, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.last = Some(Err(format!("A request failed: {failure}")));
                return;
            }
        };
        match done {
            Done::Loaded(reached) => self.loaded(ctx, reached),
            Done::FormatSet(set) => {
                self.waiting = None;
                self.last = Some(set.map(|format| match format {
                    Some(format) => format!("Format set: {format}"),
                    None => "No format: the card is not recorded".to_owned(),
                }));
                self.edited = false;
                self.feed.read_within(ctx, Duration::ZERO);
            }
            Done::SetupSet(set) => {
                self.waiting = None;
                self.last = Some(set.map(|_| "Setup saved: recordings keep it".to_owned()));
                self.edited = false;
                self.feed.read_within(ctx, Duration::ZERO);
            }
        }
    }

    /// The card as read: the forms follow it unless the person changed them.
    fn loaded(&mut self, ctx: &egui::Context, reached: Result<Reach, String>) {
        if let Ok(Reach::Up(card)) = &reached
            && !self.edited
        {
            self.format = card.format;
            self.setup = card.setup.clone();
        }
        self.reached = Some(reached);
        self.feed.read_within(ctx, Duration::from_millis(REREAD.get()));
    }
}

/// The name of each channel of `format`, or of the card's device format, from the driver where it gives one.
fn channel_names(card: &Card, format: Option<Format>) -> Vec<String> {
    let format = format.or(card.format).or(card.probe.device_format);
    let channels = format.map_or(card.probe.channel_names.len(), |format| usize::from(format.channels.get()));
    (0..channels).map(|at| card.probe.channel_names.get(at).cloned().unwrap_or_default()).collect()
}

/// Draws where the card of `role` stands when it can't be used; the card when it can.
fn card_state<'a>(ui: &mut Ui, reached: Option<&'a Result<Reach, String>>, role: &str) -> Option<&'a Card> {
    match reached {
        None => {
            ui.muted_label(format!("Reaching {role}…"));
        }
        Some(Err(why)) => {
            ve_theme::props::notice(ui, Tone::Crit, format!("{role} cannot be reached: {why}"));
        }
        Some(Ok(Reach::Absent)) => {
            ui.label("No sound card connected.").on_hover_text(format!("No device is connected as {role}"));
        }
        Some(Ok(Reach::Up(card))) => return Some(card),
    }
    None
}

/// The card's name, where it is plugged and how it is opened.
fn header(ui: &mut Ui, card: &Card) {
    let endpoint = &card.probe.endpoint;
    ui.horizontal_wrapped(|ui| {
        ui.strong(endpoint.name.as_str())
            .on_hover_text(format!("The input as the system names it, id {}", endpoint.id));
        ui.muted_label(endpoint.device.as_str()).on_hover_text("The device the input belongs to");
        if let Some(usb) = &endpoint.usb {
            ui.muted_label(usb.to_string())
                .on_hover_text("Its USB id, serial where it has one, and the port it is in");
        }
        ui.muted_label(card.probe.backend.as_str())
            .on_hover_text("How the input is opened: nothing else shares it");
    });
}

/// What the card says, each with its tone and whether it keeps a recording from starting.
fn notices(ui: &mut Ui, notices: &[NoticeOwned]) {
    if notices.is_empty() {
        ui.muted_label("No notices: the card records as it is set.")
            .on_hover_text("Nothing scales, mutes, holds or limits this input now");
        return;
    }
    for notice in notices {
        let (tone, kind) = if notice.blocks() {
            (Tone::Crit, "blocks recording")
        } else {
            (Tone::Warn, "note")
        };
        ve_theme::props::notice(ui, tone, format!("{kind}: {}", sentence(&notice.to_string())));
    }
}

/// `text` with its first letter in capitals.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
