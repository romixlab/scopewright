//! What the folds share: a fold with a header of its own, a title with its summary, rows of a name and its value,
//! names for screen readers and tests, and the tone of each phase.

use egui::collapsing_header::CollapsingState;
use egui::{Response, RichText, Ui, WidgetInfo, WidgetType};
use sw_audio_in::Phase;
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// How much a kept, no longer live value is shaded: the settings of a role without its device, the last recording's
/// readings.
pub(crate) const KEPT_OPACITY: f32 = 0.55;

/// Width of the names in a fold's rows, in points.
pub(crate) const NAME_WIDTH: f32 = 92.0;

/// Names the control `response` `name` for screen readers and tests.
pub(crate) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// A fold `salt` of the panel, open at first; closed and kept closed while `closed`. `header` draws its title line
/// beside the toggle, `body` what it holds.
pub(crate) fn fold(ui: &mut Ui, salt: &str, closed: bool, header: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(("audio-input", salt));
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, true);
    if closed {
        state.set_open(false);
    }
    state.show_header(ui, header).body(body);
}

/// A fold's title, with what it holds in a few words after it, muted.
pub(crate) fn title(ui: &mut Ui, title: &str, summary: &str, about: &str) {
    Tip::new(title).text(about).show(ui.label(title));
    if !summary.is_empty() {
        ui.muted_label(summary);
    }
}

/// A row of a fold: `name`, muted, in a column of its own, then what `value` draws, wrapped at the panel's edge.
pub(crate) fn row<R>(ui: &mut Ui, name: &str, value: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(NAME_WIDTH, ui.spacing().interact_size.y), egui::Sense::hover());
        let color = Tokens::of_ui(ui).colors.text_muted;
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            egui::TextStyle::Body.resolve(ui.style()),
            color,
        );
        ui.horizontal_wrapped(value).inner
    })
    .inner
}

/// `text` in the monospace face: numbers, ids, formats.
pub(crate) fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

/// A label of `text` in `tone`'s ink, kept legible on the panel.
pub(crate) fn toned(ui: &mut Ui, tone: Tone, text: RichText) -> Response {
    let t = Tokens::of_ui(ui);
    let ink = t.legible(tone.ink(&t), ui.visuals().panel_fill);
    ui.label(text.color(ink))
}

/// The tone a phase's badge takes: a recording, a stop and anything that keeps one from starting stand out.
pub(crate) fn phase_tone(phase: Phase) -> Tone {
    match phase {
        Phase::Idle => Tone::Neutral,
        Phase::Probing => Tone::Accent,
        Phase::Recording | Phase::NoCard | Phase::Stopped | Phase::Blocked => Tone::Crit,
    }
}

/// What the phase means, for its badge's tooltip.
pub(crate) fn phase_about(phase: Phase) -> &'static str {
    match phase {
        Phase::NoCard => "No device is connected for this role: it waits for the endpoint it keeps",
        Phase::Idle => "The card is connected and not recording",
        Phase::Probing => "The card is being probed: every format is asked of it, one by one",
        Phase::Recording => "The card records into the project",
        Phase::Stopped => "The last recording stopped by itself: the device went away or failed",
        Phase::Blocked => "Something keeps a recording from starting: see the notices",
    }
}
