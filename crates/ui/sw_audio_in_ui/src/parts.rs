//! What a sound card adds to the Record panel: its set-up, its gain, its technical details and its trouble.
//!
//! [SoundParts] keeps a [View] per card, read as the audio panel reads it, and hands it to the module that draws each
//! part. What a part asks of the card goes to it as a call.

use crate::view::{Asked, View};
use crate::{details, gain, hardware, trouble};
use egui::{Context, Ui};
use std::collections::BTreeMap;
use sw_api::sw_session_api::SourceInfoOwned;
use sw_audio_in::read::SAMPLES;
use sw_panels::Api;
use sw_record_ui::{Ask, Input, InputParts, LevelControl, Trouble};

/// The sound cards' part of the Record panel. The product crate hands it to the panel.
pub struct SoundParts {
    /// The command API behind its gate, for the cards' own calls.
    _api: Api,
    /// Each card as last read, by its role.
    cards: BTreeMap<String, View>,
    /// What the person asked of a card, by its role, until [`InputParts::poll`] sends it.
    asked: Vec<(String, Asked)>,
}

impl SoundParts {
    /// The parts of every sound card over `api`.
    pub fn new(api: Api) -> Self {
        Self { _api: api, cards: BTreeMap::new(), asked: Vec::new() }
    }

    /// The card of `source`, once it was read.
    fn card(&self, source: &SourceInfoOwned) -> Option<&View> {
        self.cards.get(source.source.role.0.as_str())
    }

    /// Keeps what was `asked` of the card of `source`.
    fn ask(&mut self, source: &SourceInfoOwned, asked: Option<Asked>) {
        self.asked.extend(asked.map(|asked| (source.source.role.0.as_str().to_owned(), asked)));
    }
}

impl InputParts for SoundParts {
    fn claims(&self, source: &SourceInfoOwned) -> bool {
        source.source.path.as_str() == SAMPLES
    }

    // TODO(REC-9): read each card as the audio panel does and send what was asked
    fn poll(&mut self, _ctx: &Context, inputs: &[&SourceInfoOwned]) {
        self.cards.retain(|role, _| inputs.iter().any(|input| input.source.role.0.as_str() == role));
        self.asked.clear();
    }

    fn set_up(&mut self, ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
        let view = self.card(input.source)?;
        let asked = gain::gain(ui, view, input).or(hardware::hardware(ui, view, input));
        self.ask(input.source, asked);
        None
    }

    fn details(&mut self, ui: &mut Ui, input: Input<'_>) {
        let asked = self.card(input.source).and_then(|view| details::details(ui, view, input));
        self.ask(input.source, asked);
    }

    fn trouble(&self, input: Input<'_>) -> Vec<Trouble> {
        self.card(input.source).map(trouble::trouble).unwrap_or_default()
    }

    fn act(&mut self, input: Input<'_>, action: &'static str) {
        let asked = self.card(input.source).and_then(|view| trouble::act(view, action));
        self.ask(input.source, asked);
    }

    fn level_control(&self, source: &SourceInfoOwned) -> LevelControl {
        self.card(source).map_or(LevelControl::Unknown, gain::control)
    }
}
