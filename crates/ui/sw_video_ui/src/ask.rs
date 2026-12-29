//! The question of an agent that wants the person's voice on its film. The person said yes to the call already, so the
//! question opens the microphone: they see its level before they answer.

use crate::microphone::{Chosen, Ears, Microphone};
use crate::panel::toned;
use crate::words::clock;
use egui::{Align2, Area, Context, Id, Order, Ui, vec2};
use sw_api::sw_picture_api::video::ClipSpan;
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};
use ww_si::Millis;

/// Who wants the person's voice, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    /// The agent.
    pub who: String,
    /// What it films.
    pub what: String,
    /// When the film ends by itself; `None`: once it is stopped.
    pub longest: Option<Millis<u64>>,
}

/// What the person answered.
pub enum VoiceReply {
    /// Film, with this card.
    Voice(Chosen),
    /// Film, and record no voice.
    WithoutVoice,
    /// Do not film.
    NoFilm,
}

/// The question while it is open. Its drop closes the card.
pub struct VoiceQuestion {
    wish: Wish,
    microphone: Microphone,
}

impl VoiceQuestion {
    /// Asks about `wish`, and opens the card called `last`, or the first there is.
    pub fn new(wish: Wish, last: Option<String>, ears: &Ears<'_>) -> Self {
        let mut microphone = Microphone::new(last);
        microphone.switch(ears, true);
        Self { wish, microphone }
    }

    /// The key of the card picked.
    pub fn card(&self) -> Option<&str> {
        self.microphone.picked()
    }

    /// Draws the question over the top of the window `ctx` draws; the answer, given once.
    pub fn show(&mut self, ctx: &Context, ears: &Ears<'_>) -> Option<VoiceReply> {
        let t = Tokens::of(ctx, ctx.theme());
        let area = Area::new(Id::unique("sw_video_ui.ask")).order(Order::Foreground);
        let area = area.anchor(Align2::CENTER_TOP, vec2(0.0, t.chrome.top_bar + t.space.l));
        let shown = area.show(ctx, |ui| {
            ui.set_width(t.chrome.toast_width);
            toned(ui, &t, Tone::Warn, |ui| self.draw(ui, ears))
        });
        shown.inner
    }

    fn draw(&mut self, ui: &mut Ui, ears: &Ears<'_>) -> Option<VoiceReply> {
        let Wish { who, what, longest } = &self.wish;
        ui.strong(format!("Record your voice with the video of {what}?"));
        let length = longest.map_or_else(
            || "until it is stopped".to_owned(),
            |longest| format!("for at most {}", clock(ClipSpan::new(longest.get().saturating_mul(1_000_000)))),
        );
        ui.muted_label(format!("{who} films {what}, {length}, and gets the sound"));
        self.microphone.show(ui, ears);
        let row = ui.horizontal_wrapped(|ui| {
            let voice = ActionButton::new("Film with my voice", "Films and records what the microphone hears");
            let mut reply = ui.add(voice).clicked().then(|| self.voice(ui)).flatten();
            let without = ActionButton::new("Without the voice", "Films, and no microphone is on");
            if ui.add(without).clicked() {
                reply = Some(VoiceReply::WithoutVoice);
            }
            if ui.add(ActionButton::new("No film", "The agent gets no video")).clicked() {
                reply = Some(VoiceReply::NoFilm);
            }
            reply
        });
        row.inner
    }

    /// The yes with its card; without one the question stays, and says why.
    fn voice(&mut self, ui: &Ui) -> Option<VoiceReply> {
        match self.microphone.take() {
            Ok(chosen) => chosen.map(VoiceReply::Voice),
            Err(why) => {
                sw_panels::notice::raise(ui.ctx(), "Your voice is not recorded", why);
                None
            }
        }
    }
}
