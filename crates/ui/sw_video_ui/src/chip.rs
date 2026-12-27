//! The chip of a film in the bottom bar: who films what, for how long, and the button that stops it. It never
//! folds away: in a narrow bar it gives up its words first.

use crate::outline::{is_lit, light};
use crate::words::{clock, size};
use egui::{Align, Label, Layout, RichText, Sense, Ui, WidgetInfo, WidgetType, vec2};
use sw_api::sw_picture_api::video::{ClipId, ClipInfoOwned, ClipSpan, ClipStateOwned};
use sw_record_ui::level_bar;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, Tokens, Tone};
use ww_si::{Bytes, Percent};

/// Width of the voice's level, in points.
const LEVEL_WIDTH: f32 = 36.0;

/// The room beside the button that stops a film from which on the level of its voice is shown, in points.
const LEVEL_FROM: f32 = 150.0;

/// The least width of a chip, in points: its light and the button that stops it.
pub const CHIP_LEAST: f32 = 60.0;

/// The width of the button that mutes a voice, in points.
const MUTE_WIDTH: f32 = 32.0;

/// The voice of a film that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceHeard {
    /// Its loudest sample since the last look, against full scale.
    pub level: Percent<u8>,
    /// The person muted it.
    pub is_muted: bool,
    /// The card went away; the film goes on in silence.
    pub is_gone: bool,
}

/// A film of the screen that runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    /// The film.
    pub clip: ClipId,
    /// Who began it, where it was not the person at this app.
    pub by: Option<String>,
    /// What it is of.
    pub title: String,
    /// Its length so far.
    pub length: ClipSpan,
    /// The size of its file so far.
    pub bytes: Bytes<u64>,
    /// What it shows is not on screen.
    pub is_paused: bool,
    /// The disk runs short and nobody answered yet.
    pub is_asking: bool,
    /// The person's voice, where it has one.
    pub voice: Option<VoiceHeard>,
}

/// What the person asked of a film at its chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipAsk {
    /// End it and keep it.
    Stop(ClipId),
    /// Make its voice silence, or heard again.
    Mute(ClipId, bool),
}

impl Running {
    /// The film `info`, begun by the one called `by`, or by the person; `None` for one that does not film the screen now.
    pub fn of(info: &ClipInfoOwned, by: Option<String>) -> Option<Self> {
        let is_paused = match info.state {
            ClipStateOwned::Filming => false,
            ClipStateOwned::Paused => true,
            ClipStateOwned::Rendering(_) | ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. } | ClipStateOwned::Unknown(_) => {
                return None;
            }
        };
        Some(Self {
            clip: info.clip,
            by,
            title: info.title.to_string(),
            length: info.length,
            bytes: info.bytes,
            is_paused,
            is_asking: false,
            voice: None,
        })
    }

    /// What the chip says.
    fn text(&self) -> String {
        let length = clock(self.length);
        match (&self.by, self.is_paused) {
            (None, true) => format!("Paused: {} is not shown", self.title),
            (Some(who), true) => format!("{who}'s video is paused: {} is not shown", self.title),
            (Some(who), false) => format!("{who} films {}, {length}", self.title),
            (None, false) => format!("Video {length}, {}", size(self.bytes)),
        }
    }
}

/// The least width the chips of `films` need in all: each keeps its light, its microphone and the button that stops it.
pub fn chips_least(films: &[Running]) -> f32 {
    let voices = films.iter().filter(|film| film.voice.is_some()).count();
    films.len() as f32 * CHIP_LEAST + voices as f32 * MUTE_WIDTH
}

/// Draws the chip of `film` as wide as `ui`; what the person asked of it. In little room its words are cut and the level of its
/// voice is left out; the button that stops it is always there.
pub fn chip(ui: &mut Ui, film: &Running) -> Option<ChipAsk> {
    let drawn = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let stop = ActionButton::icon(ph::STOP, format!("Stop the video of {}", film.title), "Ends the video and keeps it");
        let stop = ui.add(stop).clicked().then_some(ChipAsk::Stop(film.clip));
        let mute = film.voice.and_then(|voice| draw_voice(ui, voice));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| words(ui, film));
        stop.or(mute.map(|is_muted| ChipAsk::Mute(film.clip, is_muted)))
    });
    drawn.inner
}

/// What the chip says of `film`, cut where there is no room.
fn words(ui: &mut Ui, film: &Running) {
    let t = Tokens::of_ui(ui);
    let text = film.text();
    let ink = if film.is_asking { Tone::Warn.ink(&t) } else { t.colors.text };
    let is_lit = is_lit(ui.ctx(), film.clip);
    let shown = RichText::new(format!("{} {text}", ph::VIDEO_CAMERA)).color(ink);
    let shown = if is_lit { shown.underline() } else { shown };
    let label = ui.add(Label::new(shown).truncate().show_tooltip_when_elided(false).selectable(false).sense(Sense::hover()));
    label.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text.as_str()));
    let why = if film.is_asking {
        "The disk runs short. The video goes on until you answer or the disk is nearly full"
    } else {
        "What is filmed has a line around it. The time while it is hidden is left out"
    };
    let foot = format!("{}, {}, {}", film.title, clock(film.length), size(film.bytes));
    let label = Tip::new(text.as_str()).text(why).foot(Some(foot)).show(label);
    light(ui.ctx(), (film.clip, true), label.hovered());
}

/// Draws the `voice` of a film from the right, with its level where there is room; the answer is whether it is to be muted, once
/// the person clicked.
fn draw_voice(ui: &mut Ui, voice: VoiceHeard) -> Option<bool> {
    if ui.available_width() >= LEVEL_FROM {
        if voice.is_gone {
            let ink = Tone::Warn.ink(&Tokens::of_ui(ui));
            ui.colored_label(ink, "No microphone");
        } else {
            let level = if voice.is_muted { Percent::new(0) } else { voice.level };
            ui.allocate_ui(vec2(LEVEL_WIDTH, ui.available_height()), |ui| level_bar(ui, level, "Your voice"));
        }
    }
    let (glyph, name, tip) = if voice.is_muted {
        (
            ph::MICROPHONE_SLASH,
            "Let your voice be heard",
            "Your voice is silent on the video now. A click brings it back",
        )
    } else {
        (
            ph::MICROPHONE,
            "Mute your voice",
            "Your voice is on the video. A click makes it silent; the video goes on",
        )
    };
    let gone = voice.is_gone.then_some("The microphone is gone. The video goes on in silence until it is back");
    let is_clicked = ui.add(ActionButton::icon(glyph, name, tip).disabled_because(gone)).clicked();
    is_clicked.then_some(!voice.is_muted)
}
