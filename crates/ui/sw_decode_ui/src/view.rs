//! Draws the panel: the decoders attached with what each does, and every decoder with its inputs to choose.

use crate::lines::{self, Wired};
use crate::model::{Ask, Attachment, Offered, Origin, Place, Reads, Refusal, Shown, Unready, doing, role, source_text};
use crate::params::{self, Forms};
use crate::rate;
use egui::{Button, ComboBox, Role, Ui, WidgetInfo};
use exact_units::Rounding;
use exact_units::prefix::Centi;
use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::DecoderDetailOwned;
use sw_api::sw_session_api::{JobInfoOwned, JobStateOwned};
use ve_device::{PanelButton, PanelCard, Section, State, block, row, sign};
use ve_theme::{Tip, Tone, UiExt as _};

/// What the panel shows besides the decoders: the state of its requests.
#[derive(Debug, Default)]
pub(crate) struct Status {
    /// The decoders and sources as last read; `None` before the first read.
    pub(crate) shown: Option<Shown>,
    /// Why the last read failed.
    pub(crate) unread: Option<String>,
    /// The command under way.
    pub(crate) waiting: Option<Ask>,
    /// What the last command came to.
    pub(crate) last: Option<Result<String, String>>,
}

/// Why there is nothing to choose.
const NO_SOURCES: &str = "No sources: connect a device or open a recording.";

/// The sources chosen, by the decoder's id and its input's name.
pub(crate) type Chosen = BTreeMap<(String, String), SourceRefOwned>;

/// What the person chose for the decoders not attached yet.
#[derive(Default)]
pub(crate) struct Choices {
    sources: Chosen,
    wired: Wired,
    forms: Forms,
    /// Why the last decoder was not attached, where it stands at a line or at the parameters; until one of them changes.
    pub(crate) refused: Option<Refusal>,
}

impl Choices {
    /// Why the session refused the parameters of `id`.
    fn refused_params(&self, id: &str) -> Option<String> {
        let refused = self.refused.as_ref()?;
        matches!(&refused.place, Place::Params { decoder } if decoder == id).then(|| refused.why.clone())
    }

    /// The line of `id` that the session refused, and why.
    fn refused_line(&self, id: &str) -> Option<(String, String)> {
        let refused = self.refused.as_ref()?;
        match &refused.place {
            Place::Line { decoder, line } if decoder == id => Some((line.clone(), refused.why.clone())),
            _ => None,
        }
    }
}

/// Draws the panel of `status`; the command the person asked for.
pub(crate) fn draw(ui: &mut Ui, status: &Status, choices: &mut Choices) -> Option<Ask> {
    let mut ask = None;
    let mut card = PanelCard::new("Decoders", "The decoders the app has and the tracks they read.");
    if status.shown.is_none() {
        card = card.state(State::unread("The session has not answered yet."));
    }
    if let Some(why) = &status.unread {
        card = card.trouble(why, "It is read again in a few seconds.");
    }
    card.show(ui, |ui| {
        if let Some(shown) = &status.shown {
            attached(ui, (shown, status), &mut ask);
            for decoder in &shown.decoders {
                ui.push_id(decoder.info.id.as_str(), |ui| available(ui, (decoder, shown, status), choices, &mut ask));
            }
            for decoder in &shown.unready {
                ui.push_id(decoder.info.id.as_str(), |ui| unready(ui, decoder));
            }
            if shown.decoders.is_empty() && shown.unready.is_empty() {
                block(ui, |ui| ui.muted_label("This build of the app has no decoders."));
            }
        }
        block(ui, |ui| sw_panels::outcome(ui, status.last.as_ref()));
    });
    ask
}

/// The decoders attached, each with its outputs, its job and the button that ends it.
fn attached(ui: &mut Ui, (shown, status): (&Shown, &Status), ask: &mut Option<Ask>) {
    Section::new(sign::DATA, "Attached").show(ui, |ui| {
        if shown.attached.is_empty() {
            ui.muted_label("None yet: choose the sources of a decoder below and attach it.");
        }
        for one in &shown.attached {
            ui.push_id(one.id.0, |ui| attachment(ui, (one, status), ask));
        }
    });
}

fn attachment(ui: &mut Ui, (one, status): (&Attachment, &Status), ask: &mut Option<Ask>) {
    let name = role(one.id);
    row(ui, &name, |ui| {
        Tip::new("Tracks")
            .text("The tracks it writes; the timeline shows them under this name.")
            .show(ui.label(one.outputs.join(", ")));
    });
    row(ui, "", |ui| job(ui, one.job.as_ref()));
    if let Some(rate) = &one.rate {
        row(ui, "", |ui| rate::show(ui, rate));
    }
    let detach = Ask::Detach(one.id);
    let label = format!("Detach {name}");
    let button = PanelButton::new(&label, "Ends the decoder and removes the tracks it wrote; what it read stays.").state(command_state(
        status,
        &detach,
        "detaching",
    ));
    if ui.add(button).clicked() {
        *ask = Some(detach);
    }
}

/// What a decoder's job does, in words.
fn job(ui: &mut Ui, job: Option<&JobInfoOwned>) {
    let Some(job) = job else {
        Tip::new("Waiting")
            .text("It starts once a recording holds all of its sources.")
            .show(ui.muted_label("waits for its sources"));
        return;
    };
    match &job.state {
        JobStateOwned::Running => {
            let percent = job.done.to_rounded::<Centi, u16>(Rounding::Floor).map_or(0, |share| share.get());
            Tip::new("Progress")
                .text("The share of the recording read so far.")
                .show(ui.label(format!("{}, {percent} %", doing(job))));
        }
        JobStateOwned::Done => {
            Tip::new("All read")
                .text("It read the whole recording and goes on with the next one.")
                .show(ui.label("all read"));
        }
        JobStateOwned::Failed { error } => {
            ve_theme::props::notice(ui, Tone::Crit, error.as_str());
        }
        JobStateOwned::Cancelled => {
            Tip::new("Cancelled")
                .text("Its job was cancelled. Detach it and attach it again to go on.")
                .show(ui.label("cancelled"));
        }
        JobStateOwned::Unknown(_) => {
            ve_theme::props::notice(ui, Tone::Warn, "its job ended in a state this app does not know");
        }
    }
}

/// One decoder of the app: what it does, what it is to read, its parameters, and the button that attaches it.
fn available(ui: &mut Ui, (decoder, shown, status): (&DecoderDetailOwned, &Shown, &Status), choices: &mut Choices, ask: &mut Option<Ask>) {
    let (id, name) = (decoder.info.id.as_str(), decoder.info.name.as_str());
    Section::new(sign::CHIP, name).show(ui, |ui| {
        ui.muted_label(decoder.info.description.as_str());
        let (line, params) = (choices.refused_line(id), choices.refused_params(id));
        let mut changed = false;
        let reads = if decoder.lines.is_empty() {
            inputs(ui, (decoder, shown), &mut choices.sources).map(Reads::Inputs)
        } else {
            let line = line.as_ref().map(|(line, why)| (line.as_str(), why.as_str()));
            lines::show(ui, (decoder, &shown.lanes), &mut choices.wired, (line, &mut changed)).map(Reads::Lines)
        };
        let params = params::show(ui, decoder, &mut choices.forms, (params.as_deref(), &mut changed));
        if changed && (choices.refused_line(id).is_some() || choices.refused_params(id).is_some()) {
            choices.refused = None;
        }
        let attach = reads.and_then(|reads| {
            Ok(Ask::Attach {
                decoder: id.to_owned(),
                name: name.to_owned(),
                reads,
                params: params?,
            })
        });
        let state = match &attach {
            Ok(attach) => command_state(status, attach, "attaching"),
            Err(why) => State::not_now(why.as_str()),
        };
        let label = format!("Attach {name}");
        let button = PanelButton::new(&label, "Decodes what is recorded of these sources, then follows new recordings.").state(state);
        if ui.add(button).clicked() {
            *ask = attach.ok();
        }
    });
}

/// A source for each input of `decoder`.
///
/// # Errors
///
/// Which one is missing.
fn inputs(ui: &mut Ui, (decoder, shown): (&DecoderDetailOwned, &Shown), chosen: &mut Chosen) -> Result<Vec<SourceRefOwned>, String> {
    let (id, name) = (decoder.info.id.as_str(), decoder.info.name.as_str());
    let mut inputs = Vec::new();
    let mut missing = None;
    for input in decoder.inputs.iter() {
        let port = input.name.as_str();
        let key = (id.to_owned(), port.to_owned());
        row(ui, port, |ui| {
            source(ui, (name, port, input.item_type.as_str()), &shown.sources, (&key, &mut *chosen))
        });
        match chosen.get(&key).filter(|source| can_take(source, (&shown.sources, input.item_type.as_str()))) {
            Some(source) => inputs.push(source.clone()),
            None => missing = missing.or(Some(port)),
        }
    }
    match missing {
        Some(_) if shown.sources.is_empty() => Err(NO_SOURCES.to_owned()),
        Some(port) => Err(format!("Choose a source for {port} first.")),
        None => Ok(inputs),
    }
}

/// A decoder that cannot be attached now: why, and its button, held back.
fn unready(ui: &mut Ui, decoder: &Unready) {
    let name = decoder.info.name.as_str();
    Section::new(sign::CHIP, name).show(ui, |ui| {
        ui.muted_label(decoder.info.description.as_str());
        ve_theme::props::notice(ui, Tone::Warn, decoder.why.as_str());
        let label = format!("Attach {name}");
        let about = "Decodes what is recorded of its sources, then follows new recordings.";
        ui.add(PanelButton::new(&label, about).state(State::not_now(decoder.why.as_str())));
    });
}

/// The choice of the source that `port` of decoder `name` reads, items of `item_type`.
fn source(ui: &mut Ui, (name, port, item_type): (&str, &str, &str), sources: &[Offered], (key, chosen): (&(String, String), &mut Chosen)) {
    let current = chosen.get(key).cloned();
    let text = match &current {
        Some(source) if is_known(source, sources) => source_text(source),
        Some(source) => format!("{} (gone)", source_text(source)),
        None => "choose a source".to_owned(),
    };
    let combo = ComboBox::from_id_salt(port).selected_text(text).show_ui(ui, |ui| {
        if sources.is_empty() {
            ui.muted_label(NO_SOURCES);
        }
        for offered in sources {
            let is_picked = current.as_ref() == Some(&offered.source);
            let about = match &offered.of {
                Origin::Device => "Its device is connected.",
                Origin::Stored => "This session or its project holds it.",
                Origin::Decoder { .. } => "What another decoder makes; this one starts anew when that one does.",
            };
            let (text, off) = (source_text(&offered.source), offered.off(item_type));
            let option = ui.add_enabled(off.is_none(), Button::selectable(is_picked, text.clone()));
            if Tip::new(text).text(about).off_because(off).show(option).clicked() {
                chosen.insert(key.clone(), offered.source.clone());
            }
        }
    });
    let label = format!("Source of {port} for {name}");
    let response = combo.response;
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, response.enabled(), &label));
    Tip::new("Source")
        .text(format!("The track it reads. It takes items of the type {item_type}."))
        .show(response);
}

fn is_known(source: &SourceRefOwned, sources: &[Offered]) -> bool {
    sources.iter().any(|known| known.source == *source)
}

/// Whether an input of items of `item_type` can take `source`, one of `sources`.
fn can_take(source: &SourceRefOwned, (sources, item_type): (&[Offered], &str)) -> bool {
    sources.iter().any(|known| known.source == *source && known.off(item_type).is_none())
}

/// The state of the control that sends `ask`: at work with the word `busy` while it is under way, held back while another
/// command is.
fn command_state(status: &Status, ask: &Ask, busy: &str) -> State {
    match &status.waiting {
        Some(waiting) if waiting == ask => State::busy(busy),
        Some(_) => State::not_now("Another request is under way."),
        None => State::Ready,
    }
}
