//! The take in the recording fold: its size and number in the fold's title, and the strip of its marks, from its first
//! frame to its last.

use crate::look::{self, toned};
use crate::numbers;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use eventfull_audio_in::{CountersOwned, EventOwned, Rate, TakeOwned};
use exact_units::Count;
use exact_units::units::Frame;
use sw_audio_in::take as said;
use ve_dash::Readout;
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// Height of the strip, in points.
const STRIP_HEIGHT: f32 = 18.0;
/// How far a mark's line stands out of the strip above and below, in points.
const OVERSHOOT: f32 = 4.0;
/// Height of the row of words under the strip, in points.
const WORDS_HEIGHT: f32 = 16.0;
/// Width kept right of the strip for how many marks it has, in points.
const MARKS_ROOM: f32 = 150.0;
/// How near the pointer comes to a mark to read it, in points.
const NEAR: f32 = 5.0;

/// The take in the fold's title after its length: its frames, its size, its number; `running` while it is written.
pub(crate) fn summary(ui: &mut Ui, counters: &CountersOwned, take: Option<&TakeOwned>, (role, running): (&str, bool)) {
    let muted = Tokens::of_ui(ui).colors.text_muted;
    let frames = Readout::new("Frames recorded", numbers::frames(counters.frames)).color(muted);
    Tip::new("Frames recorded").text("Frames read since Record").show(ui.add(frames));
    let Some(take) = take else {
        return;
    };
    ui.muted_label("·");
    let size = Readout::new("Size of the take", numbers::size(take.stored)).color(muted);
    Tip::new("Size of the take")
        .text("What the take's sealed data holds in the project")
        .show(ui.add(size));
    let number = take.number.get();
    let place = if running {
        format!("in the project · take {number} of {role}")
    } else {
        format!("kept as take {number}")
    };
    Tip::new("Take").text("Its number among the takes of the role").show(ui.muted_label(place));
}

/// The strip of `take`'s marks at `rate`: a line where something happened, what it was under it, and a tint where the
/// device scaled the samples.
pub(crate) fn strip(ui: &mut Ui, take: &TakeOwned, rate: Rate) {
    let t = Tokens::of_ui(ui);
    let gone = take.marks.iter().any(|mark| matches!(mark.event, EventOwned::Stopped { .. }));
    ui.add_space(t.space.s);
    ui.horizontal(|ui| {
        ui.small("Take");
        ui.small(if gone {
            "kept up to the stop; nothing after it is made up"
        } else {
            "marks on the take's track: gaps, padding, gain changes"
        });
    });
    let size = vec2(ui.available_width(), STRIP_HEIGHT + 2.0 * OVERSHOOT + WORDS_HEIGHT);
    let (outer, response) = ui.allocate_exact_size(size, Sense::hover());
    let bar = Rect::from_min_max(
        pos2(outer.left() + look::NAME_WIDTH, outer.top() + OVERSHOOT),
        pos2(outer.right() - MARKS_ROOM, outer.top() + OVERSHOOT + STRIP_HEIGHT),
    );
    if !bar.is_positive() {
        return;
    }
    let length = take.length.get().max(1);
    let x = |at: Count<Frame, u64>| bar.left() + bar.width() * (at.get() as f64 / length as f64).clamp(0.0, 1.0) as f32;
    let painter = ui.painter();
    painter.rect_filled(bar, t.radius.s, t.colors.surface_raised);
    for (from, to) in said::scaled(take) {
        let span = Rect::from_min_max(pos2(x(from), bar.top()), pos2(x(to), bar.bottom()));
        painter.rect_filled(span, 0.0, t.colors.warn.gamma_multiply(0.18));
    }
    painter.rect_stroke(bar, t.radius.s, Stroke::new(t.stroke.thin, t.colors.line), StrokeKind::Inside);
    let words = marks(ui, take, rate, (bar, &x));
    ends(ui, take, rate, bar, &words);
    count(ui, take, outer, bar);
    if let Some(pointer) = response.hover_pos()
        && let Some(about) = near(take, rate, pointer, &x)
    {
        Tip::new("Marks here").text(about).show(response);
    }
}

/// The words under the strip drawn so far, where each lies.
type Taken = Vec<Rect>;

/// The marks of `take` on the strip: a line each, and its words where they do not cover the words before.
fn marks(ui: &Ui, take: &TakeOwned, rate: Rate, (bar, x): (Rect, &impl Fn(Count<Frame, u64>) -> f32)) -> Taken {
    let t = Tokens::of_ui(ui);
    let mut taken = Vec::new();
    for mark in &take.marks {
        let tone = if matches!(mark.event, EventOwned::Stopped { .. }) {
            Tone::Crit
        } else {
            Tone::Warn
        };
        let at = x(mark.at);
        let line = bar.top() - OVERSHOOT..=bar.bottom() + OVERSHOOT;
        ui.painter().vline(at, line, Stroke::new(t.stroke.thick, tone.color(&t)));
        let text = format!("{} {}", said::mark_place(mark, rate), said::mark_word(&mark.event));
        word(ui, text, at, bar, t.legible(tone.ink(&t), ui.visuals().panel_fill), &mut taken);
    }
    taken
}

/// The take's start and end under the strip, each where no mark's words are.
fn ends(ui: &Ui, take: &TakeOwned, rate: Rate, bar: Rect, words: &Taken) {
    let muted = Tokens::of_ui(ui).colors.text_muted;
    let mut taken = words.clone();
    word(ui, said::minutes(Count::new(0), rate), bar.left(), bar, muted, &mut taken);
    word(ui, said::minutes(take.length, rate), bar.right(), bar, muted, &mut taken);
}

/// `text` under the strip `bar`, centred at `at`, unless it would cover one of `taken`.
fn word(ui: &Ui, text: String, at: f32, bar: Rect, color: Color32, taken: &mut Taken) {
    let gap = Tokens::of_ui(ui).space.xs;
    let font: FontId = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text, font, color);
    let rect = Align2::CENTER_TOP.anchor_size(pos2(at, bar.bottom() + OVERSHOOT), galley.size());
    if taken.iter().any(|other| other.expand2(vec2(gap, 0.0)).intersects(rect)) {
        return;
    }
    taken.push(rect);
    ui.painter().galley(rect.min, galley, color);
}

/// How many marks the take has, right of the strip `bar` in `outer`.
fn count(ui: &mut Ui, take: &TakeOwned, outer: Rect, bar: Rect) {
    let t = Tokens::of_ui(ui);
    let place = Rect::from_min_max(pos2(bar.right() + t.space.l, bar.top()), pos2(outer.right(), bar.bottom()));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(layout), |ui| {
        let text = RichText::new(said::mark_count(take)).small();
        let label = if take.marks.is_empty() {
            ui.label(text.color(t.colors.text_muted))
        } else {
            toned(ui, Tone::Warn, text)
        };
        Tip::new("Marks of the take")
            .text("What happened in the take, each where it happened; the recording keeps them with its samples")
            .show(label);
    });
}

/// What the marks of `take` near `pointer` say, a line each; `None` with none near.
fn near(take: &TakeOwned, rate: Rate, pointer: Pos2, x: &impl Fn(Count<Frame, u64>) -> f32) -> Option<String> {
    let lines: Vec<String> = take
        .marks
        .iter()
        .filter(|mark| (x(mark.at) - pointer.x).abs() <= NEAR)
        .map(|mark| {
            let told = said::told(mark, rate);
            format!("{}: {}", told.what, told.place)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
