//! A flag or a bar of the lane: how it is drawn, its card, and what clicks and keys on it do.

use super::ScriptsLane;
use crate::flags::{self, Spot, name, nth, start};
use crate::left::{Ask, lock};
use crate::look::{Look, Told};
use crate::menu::of_flag;
use crate::on_item::Waits;
use crate::play::when;
use crate::stretch;
use crate::{armed, when as runs_when};
use egui::{Align2, Key, Modifiers, Painter, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use eventfull_timeline::card::Card;
use eventfull_timeline::cut;
use eventfull_timeline::frame::Frame;
use eventfull_timeline::lane_view::ViewCx;
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState};
use std::ops::Range;
use sw_capture::Tick;
use sw_script_api::{EntryListOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptRunId};
use ve_theme::Tokens;
use ve_theme::icons::{Icon, IconImage};

/// Room about a flag's sign and words, in points.
pub(super) const FLAG_PAD_PX: f32 = 4.0;
/// The side of a flag's sign, in points.
const SIGN_PX: f32 = 14.0;
/// The least length of the bracket over a short span, and how far its ends reach, in points.
const BRACKET_PX: f32 = 4.0;
/// The widest the card over a flag gets, in points.
const TIP_PX: f32 = 340.0;
/// Most scripts the card over several lists; the menu lists all.
const LISTED_MAX: usize = 8;

impl ScriptsLane {
    /// Draws the flag or bar at `spot` for its entries of `list`, in the `row` across `frame`, and takes the pointer and keys on
    /// it. `least` is the least room of a flag.
    pub(super) fn flag(
        &self,
        ui: &Ui,
        (cx, view, frame): (&ViewCx<'_>, &ViewState, &Frame),
        (spot, row, least): (&Spot, &Range<f32>, f32),
        (list, told): (&EntryListOwned, Told<'_>),
    ) {
        let entries: Vec<&ScriptEntryInfoOwned> = spot.group.iter().filter_map(|&n| nth(&list.entries, n)).collect();
        let Some(first) = entries.first() else { return };
        let (text, look) = said(&entries, told);
        let (theme, painter) = (cx.theme, ui.painter());
        let words = painter.layout_no_wrap(text.clone(), theme.label_font(), theme.colors.ink).size().x;
        let wanted = SIGN_PX + words + 3.0 * FLAG_PAD_PX + 1.0;
        let face = |spot: &Spot| face((frame, theme), (spot, row), (wanted, least));
        let (sense, label) = if entries.len() == 1 {
            (Sense::click_and_drag(), text.clone())
        } else {
            (Sense::click(), format!("{} scripts", entries.len()))
        };
        let response = ui.interact(face(spot), ui.scope_id().with(("sw-script-flag", first.entry)), sense);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let mut shown = spot.clone();
        if let Some(there) = self.dragged(ui, (view, frame), (&response, spot, least), first) {
            let line = Stroke::new(theme.sizes.emphasis_px, theme.colors.accent);
            pole(painter, frame, there.start.into(), line);
            if there.end > there.start {
                pole(painter, frame, there.end.into(), line);
            }
            (shown.at, shown.to) = (there.start, there.end);
        }
        // one that a drag makes shorter than a flag stays a bar until it is let go of
        let rect = if spot.is_bar(least) {
            bar((frame, row), &shown, theme)
        } else {
            face(&shown)
        };
        sign(ui, (theme, rect), (&text, look), &response);
        if !spot.is_bar(least) && spot.to > spot.at {
            bracket(painter, (frame, row), &shown, Stroke::new(theme.sizes.emphasis_px, look.colour(theme, ui.ctx())));
        }
        self.answer(ui, (theme, response), &entries, told);
    }

    /// Takes the clicks and keys on the flag `response` of `entries`, and shows their card.
    fn answer(&self, ui: &Ui, (theme, response): (&Theme, Response), entries: &[&ScriptEntryInfoOwned], told: Told<'_>) {
        let (no_scripts, report) = {
            let left = lock(&self.shared);
            (left.no_scripts, left.report.clone())
        };
        let no_run = |entry: &ScriptEntryInfoOwned| no_scripts.or_else(|| stretch::no_run(entry, report.as_deref()));
        if let Some(asked) = of_flag(&response, entries, &no_run) {
            self.ask(asked);
        }
        if let [entry] = entries {
            self.clicked(&response, entry, told);
            let delete = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
            if response.has_focus() && (delete(Key::Delete) || delete(Key::Backspace)) {
                self.ask(Ask::Remove(entry.entry));
            }
        }
        let output = self.output(&response, entries);
        response.on_hover_ui(|ui| tip(ui, theme, (entries, told), output.as_deref()));
    }

    /// Does what a click on the flag `response` of `entry` alone asks: a double click, or one on a failed script, opens it.
    fn clicked(&self, response: &Response, entry: &ScriptEntryInfoOwned, told: Told<'_>) {
        let is_failed = matches!(entry.state, ScriptEntryStateOwned::Failed { .. });
        if response.double_clicked() || (response.clicked() && is_failed) {
            self.ask(Ask::Open(entry.script));
        } else if response.clicked() {
            response.request_focus();
            if let Some(at) = told.first(entry) {
                self.ask(Ask::GoTo(at));
            } else if armed::waits_for_yes(entry, told) {
                self.ask(Ask::Show);
            }
        }
    }

    /// The last line the script of `entries` printed, once it was read; asked for while the pointer is on its flag.
    fn output(&self, response: &Response, entries: &[&ScriptEntryInfoOwned]) -> Option<String> {
        let [entry] = entries else { return None };
        let run = run_of(entry)?;
        let mut left = lock(&self.shared);
        if response.hovered() {
            left.hovered = Some(run);
        }
        left.output
            .as_ref()
            .filter(|(of, line)| *of == run && !line.is_empty())
            .map(|(_, line)| line.clone())
    }
}

/// What a flag or bar of `entries` says, and how it looks.
fn said(entries: &[&ScriptEntryInfoOwned], told: Told<'_>) -> (String, Look) {
    if let [entry] = entries {
        let (word, look) = told.word(entry);
        return (format!("{}, {word}", name(entry)), look);
    }
    let looks = entries.iter().map(|entry| told.word(entry).1);
    let look = looks.max_by_key(|look| rank(*look)).unwrap_or(Look::Quiet);
    (format!("\u{d7}{}", entries.len()), look)
}

/// The rectangle of `spot` in `row`: a bar, or a flag that is `wanted` points long where it has the room.
fn face((frame, theme): (&Frame, &Theme), (spot, row): (&Spot, &Range<f32>), (wanted, least): (f32, f32)) -> Rect {
    if spot.is_bar(least) {
        return bar((frame, row), spot, theme);
    }
    let end = row.end - 1.0;
    match frame.o {
        Orientation::Horizontal => {
            let to = spot.at + wanted.min(spot.room - 1.0);
            frame.rect(spot.at.into(), to.into(), row.start, end)
        }
        Orientation::Vertical => {
            let to = spot.at + theme.sizes.comment_row_px - 1.0;
            frame.rect(spot.at.into(), to.into(), row.start, (row.start + wanted).min(end))
        }
    }
}

/// The rectangle of the bar `spot` in `row`; a hairline is left between two that touch.
fn bar((frame, row): (&Frame, &Range<f32>), spot: &Spot, theme: &Theme) -> Rect {
    let to = (spot.to - theme.sizes.hairline_px).max(spot.at + theme.sizes.hairline_px);
    frame.rect(spot.at.into(), to.into(), row.start, row.end - 1.0)
}

/// Draws a face at `rect` with the sign of `look` and `text`, as much as fits.
fn sign(ui: &Ui, (theme, rect): (&Theme, Rect), (text, look): (&str, Look), response: &Response) {
    let (painter, corner) = (ui.painter(), theme.sizes.corner_px);
    painter.rect_filled(rect, corner, theme.colors.raised);
    let is_lit = response.hovered() || response.has_focus();
    let edge = if is_lit { theme.sizes.emphasis_px } else { theme.sizes.hairline_px };
    let ink = if response.has_focus() {
        theme.colors.accent
    } else {
        look.colour(theme, ui.ctx())
    };
    painter.rect_stroke(rect, corner, Stroke::new(edge, ink), StrokeKind::Inside);
    // a bar along a time that runs down says it at its top
    let line = rect.with_max_y(rect.bottom().min(rect.top() + theme.sizes.comment_row_px - 1.0));
    let sign = Rect::from_center_size(line.left_center() + vec2(FLAG_PAD_PX + SIGN_PX / 2.0, 0.0), egui::Vec2::splat(SIGN_PX));
    let left = sign.right() + FLAG_PAD_PX;
    let room = rect.right() - left - FLAG_PAD_PX;
    if room < 0.0 {
        return;
    }
    IconImage::new(Icon::Glyph(look.icon()))
        .ink(look.colour(theme, ui.ctx()))
        .paint(painter, &Tokens::of_ui(ui), sign);
    let font = theme.label_font();
    let (shown, _) = cut::fit(painter, text, &font, room);
    painter.text(egui::pos2(left, line.center().y), Align2::LEFT_CENTER, shown, font, theme.colors.ink);
}

/// Draws a bracket at the far edge of `row` over the span of `spot`, which is too short for a bar.
fn bracket(painter: &Painter, (frame, row): (&Frame, &Range<f32>), spot: &Spot, stroke: Stroke) {
    let (from, to) = (f64::from(spot.at), f64::from(spot.to.max(spot.at + BRACKET_PX)));
    let (foot, top) = (row.end - 1.0, row.end - 1.0 - BRACKET_PX);
    let line = |a, b| {
        painter.line_segment([a, b], stroke);
    };
    line(frame.pt(from, foot), frame.pt(to, foot));
    line(frame.pt(from, foot), frame.pt(from, top));
    line(frame.pt(to, foot), frame.pt(to, top));
}

/// The run that `entry` started last.
fn run_of(entry: &ScriptEntryInfoOwned) -> Option<ScriptRunId> {
    match entry.state {
        ScriptEntryStateOwned::Running(run)
        | ScriptEntryStateOwned::Ending(run)
        | ScriptEntryStateOwned::Ran(run)
        | ScriptEntryStateOwned::Stopped(run)
        | ScriptEntryStateOwned::Failed { run, .. } => Some(run),
        _ => None,
    }
}

/// Whether `run` of `entry` still goes on.
pub(crate) fn runs(entry: &ScriptEntryInfoOwned, run: ScriptRunId) -> bool {
    matches!(entry.state, ScriptEntryStateOwned::Running(of) | ScriptEntryStateOwned::Ending(of) if of == run)
}

/// Which look one flag of several shows: the one a person looks for first is the highest.
const fn rank(look: Look) -> u8 {
    match look {
        Look::Quiet => 0,
        Look::Went | Look::Passed { .. } => 1,
        Look::Live => 2,
        Look::Warns => 3,
        Look::Runs => 4,
        Look::Fails | Look::Broke { .. } => 5,
    }
}

/// A line across `frame` at `along`.
pub(super) fn pole(painter: &Painter, frame: &Frame, along: f64, stroke: Stroke) {
    painter.line_segment([frame.sharp(along, 0.0), frame.sharp(along, frame.thick())], stroke);
}

/// The card over a flag of `entries`, with what the only one printed last.
fn tip(ui: &mut Ui, theme: &Theme, (entries, told): (&[&ScriptEntryInfoOwned], Told<'_>), output: Option<&str>) {
    ui.set_max_width(TIP_PX);
    let mut card = Card::new(ui, theme);
    let at = |entry: &ScriptEntryInfoOwned| start(entry).map(|at| when(Tick(at.raw()))).unwrap_or_default();
    if let [entry] = entries {
        let (word, _) = told.word(entry);
        card.title(name(entry), eventfull_view::card::Mark::None, &word);
        let span = flags::stretch(entry);
        card.line(&match span {
            Some(span) => format!("from {}", stretch::from_to(span)),
            None => format!("at {}", at(entry)),
        });
        card.line(&runs_when::said(entry.when));
        if let Some(waits) = Waits::of(entry) {
            card.line(&format!("waits for {}, {}", waits.filter, waits.how_often()));
        }
        if let Some(why) = told.why(entry) {
            card.text(&why);
        }
        if let Some(late) = entry.late {
            card.line(&format!("started {late:#} after its time"));
        }
        if let Some(output) = output {
            card.text(&format!("Printed last: {output}"));
        }
        card.note(if span.is_some() {
            "double click to edit it, drag to move it or an end of it, Delete takes it away, right click for more"
        } else {
            "double click to edit it, drag to move it, Delete takes it away, right click for more"
        });
        return;
    }
    card.title(&format!("{} scripts", entries.len()), eventfull_view::card::Mark::None, "");
    for entry in entries.iter().take(LISTED_MAX) {
        card.text(&format!("{}, {}", name(entry), told.word(entry).0));
        card.line(&at(entry));
    }
    if entries.len() > LISTED_MAX {
        card.note(&format!("and {} later ones, in the menu", entries.len() - LISTED_MAX));
    }
    card.note("zoom in to part them, right click for each");
}
