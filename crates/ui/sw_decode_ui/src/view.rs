//! Draws the panel: the decoders attached with what each does, and every decoder with its inputs to choose.

use crate::model::{Ask, Attachment, Shown, Unready, doing, role, source_text};
use crate::rate;
use egui::{ComboBox, Ui, WidgetInfo, WidgetType};
use exact_units::Rounding;
use exact_units::prefix::Centi;
use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::DecoderDetailOwned;
use sw_api::sw_session_api::{JobInfoOwned, JobStateOwned, SourceInfoOwned};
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

/// Draws the panel of `status`; the command the person asked for.
pub(crate) fn draw(ui: &mut Ui, status: &Status, chosen: &mut Chosen) -> Option<Ask> {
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
                ui.push_id(decoder.info.id.as_str(), |ui| available(ui, (decoder, shown, status), chosen, &mut ask));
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

/// One decoder of the app: what it does, a source for each input, and the button that attaches it.
fn available(ui: &mut Ui, (decoder, shown, status): (&DecoderDetailOwned, &Shown, &Status), chosen: &mut Chosen, ask: &mut Option<Ask>) {
    let (id, name) = (decoder.info.id.as_str(), decoder.info.name.as_str());
    Section::new(sign::CHIP, name).show(ui, |ui| {
        ui.muted_label(decoder.info.description.as_str());
        let mut inputs = Vec::new();
        let mut missing = None;
        for input in decoder.inputs.iter() {
            let port = input.name.as_str();
            let key = (id.to_owned(), port.to_owned());
            row(ui, port, |ui| {
                source(ui, (name, port, input.item_type.as_str()), &shown.sources, (&key, &mut *chosen))
            });
            match chosen.get(&key).filter(|source| is_known(source, &shown.sources)) {
                Some(source) => inputs.push(source.clone()),
                None => missing = missing.or(Some(port)),
            }
        }
        let attach = Ask::Attach {
            decoder: id.to_owned(),
            name: name.to_owned(),
            hash: decoder.params_hash,
            inputs,
        };
        let state = match missing {
            Some(_) if shown.sources.is_empty() => State::not_now(NO_SOURCES),
            Some(port) => State::not_now(format!("Choose a source for {port} first.")),
            None => command_state(status, &attach, "attaching"),
        };
        let label = format!("Attach {name}");
        let button = PanelButton::new(&label, "Decodes what is recorded of these sources, then follows new recordings.").state(state);
        if ui.add(button).clicked() {
            *ask = Some(attach);
        }
    });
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
fn source(
    ui: &mut Ui,
    (name, port, item_type): (&str, &str, &str),
    sources: &[SourceInfoOwned],
    (key, chosen): (&(String, String), &mut Chosen),
) {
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
            let about = if offered.live {
                "Its device is connected."
            } else {
                "On a tape of this session."
            };
            let text = source_text(&offered.source);
            let option = ui.selectable_label(is_picked, text.clone());
            if Tip::new(text).text(about).show(option).clicked() {
                chosen.insert(key.clone(), offered.source.clone());
            }
        }
    });
    let label = format!("Source of {port} for {name}");
    let response = combo.response;
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, response.enabled(), &label));
    Tip::new("Source")
        .text(format!("The track it reads. It takes items of the type {item_type}."))
        .show(response);
}

fn is_known(source: &SourceRefOwned, sources: &[SourceInfoOwned]) -> bool {
    sources.iter().any(|known| known.source == *source)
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
