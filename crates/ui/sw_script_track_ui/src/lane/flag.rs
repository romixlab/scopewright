//! A flag of the lane: how it is drawn, its card, and what clicks, drags and keys on it do.

use super::ScriptsLane;
use crate::flags::{Look, Spot, name, start, why, word};
use crate::menu::{change, of_flag, when};
use crate::play::time;
use crate::track::{Ask, lock};
use egui::{Align2, Key, Modifiers, Painter, PointerButton, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, vec2};
use eventfull_time::Rounding;
use eventfull_timeline::card::Card;
use eventfull_timeline::cut;
use eventfull_timeline::frame::Frame;
use eventfull_timeline::lane_view::ViewCx;
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState, Viewport};
use sw_capture::Tick;
use sw_script_api::{
    EntriesSwitch, EntryListOwned, EntryPlace, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptRunId,
};
use ve_theme::Tokens;
use ve_theme::icons::{Icon, IconImage};

/// Room about a flag's sign and words, in points.
pub(super) const FLAG_PAD_PX: f32 = 4.0;
/// The side of a flag's sign, in points.
const SIGN_PX: f32 = 14.0;
/// The widest the card over a flag gets, in points.
const TIP_PX: f32 = 340.0;
/// Most scripts the card over several lists; the menu lists all.
const LISTED_MAX: usize = 8;

impl ScriptsLane {
    /// Draws the flag at `spot` for `entries`, in the row at `across` of `frame`, and takes the pointer and keys on it.
    pub(super) fn flag(
        &self,
        ui: &Ui,
        (cx, view, frame): (&ViewCx<'_>, &ViewState, &Frame),
        (spot, across): (&Spot, f32),
        list: &EntryListOwned,
    ) {
        let entries: Vec<&ScriptEntryInfoOwned> = spot.group.iter().filter_map(|&n| list.entries.get(n)).collect();
        let Some(first) = entries.first() else { return };
        let looks = entries.iter().map(|entry| word(entry, list.switch));
        let (text, look) = match entries[..] {
            [entry] => {
                let (word, look) = word(entry, list.switch);
                (format!("{}, {word}", name(entry)), look)
            }
            _ => (
                format!("\u{d7}{}", entries.len()),
                looks.map(|(_, look)| look).max_by_key(|look| rank(*look)).unwrap_or(Look::Quiet),
            ),
        };
        let (theme, row_px) = (cx.theme, cx.theme.sizes.comment_row_px);
        let font = theme.label_font();
        let words = ui.painter().layout_no_wrap(text.clone(), font.clone(), theme.colors.ink).size().x;
        let wanted = SIGN_PX + words + 3.0 * FLAG_PAD_PX + 1.0;
        let at = |along: f32| match frame.o {
            Orientation::Horizontal => {
                frame.rect(along.into(), (along + wanted.min(spot.room - 1.0)).into(), across, across + row_px - 1.0)
            }
            Orientation::Vertical => {
                frame.rect(along.into(), (along + row_px - 1.0).into(), across, (across + wanted).min(frame.thick() - 1.0))
            }
        };
        let mut rect = at(spot.at);
        let sense = if entries.len() == 1 {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let response = ui.interact(rect, ui.id().with(("sw-script-flag", first.entry)), sense);
        let label = if entries.len() == 1 {
            text.clone()
        } else {
            format!("{} scripts", entries.len())
        };
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        if let Some(along) = self.dragged(ui, (view, frame), (&response, spot.at), first) {
            rect = at(along);
            pole(ui.painter(), frame, along.into(), Stroke::new(theme.sizes.emphasis_px, theme.colors.accent));
        }
        let (painter, corner) = (ui.painter(), theme.sizes.corner_px);
        painter.rect_filled(rect, corner, theme.colors.raised);
        let is_lit = response.hovered() || response.has_focus();
        let edge = if is_lit { theme.sizes.emphasis_px } else { theme.sizes.hairline_px };
        let ink = if response.has_focus() {
            theme.colors.accent
        } else {
            look.colour(theme)
        };
        painter.rect_stroke(rect, corner, Stroke::new(edge, ink), StrokeKind::Inside);
        let sign = Rect::from_center_size(rect.left_center() + vec2(FLAG_PAD_PX + SIGN_PX / 2.0, 0.0), egui::Vec2::splat(SIGN_PX));
        IconImage::new(Icon::Glyph(look.icon()))
            .ink(look.colour(theme))
            .paint(painter, &Tokens::of_ui(ui), sign);
        let left = sign.right() + FLAG_PAD_PX;
        let (shown, _) = cut::fit(painter, &text, &font, rect.right() - left - FLAG_PAD_PX);
        painter.text(egui::pos2(left, rect.center().y), Align2::LEFT_CENTER, shown, font, theme.colors.ink);
        self.answer(ui, (theme, response), &entries, list);
    }

    /// Takes the clicks and keys on the flag `response` of `entries`, and shows their card.
    fn answer(&self, ui: &Ui, (theme, response): (&Theme, Response), entries: &[&ScriptEntryInfoOwned], list: &EntryListOwned) {
        let no_scripts = lock(&self.shared).no_scripts;
        if let Some(asked) = of_flag(&response, entries, no_scripts) {
            self.ask(asked);
        }
        if let [entry] = entries {
            let is_failed = matches!(entry.state, ScriptEntryStateOwned::Failed { .. });
            if response.double_clicked() || (response.clicked() && is_failed) {
                self.ask(Ask::Open(entry.script));
            } else if response.clicked() {
                response.request_focus();
            }
            let delete = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
            if response.has_focus() && (delete(Key::Delete) || delete(Key::Backspace)) {
                self.ask(Ask::Remove(entry.entry));
            }
        }
        let output = self.output(&response, entries);
        response.on_hover_ui(|ui| tip(ui, theme, (entries, list.switch), output.as_deref()));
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

    /// How far along the flag `response` of `entry` is dragged from `at`; moves the entry once it is let go of.
    fn dragged(
        &self,
        ui: &Ui,
        (view, frame): (&ViewState, &Frame),
        (response, at): (&Response, f32),
        entry: &ScriptEntryInfoOwned,
    ) -> Option<f32> {
        if !matches!(entry.place, Some(EntryPlace::Moment(_))) || !response.sense.senses_drag() {
            return None;
        }
        let id = response.id.with("dragged");
        if response.drag_started_by(PointerButton::Primary) {
            ui.data_mut(|data| data.insert_temp(id, 0.0_f32));
        }
        let mut by: f32 = ui.data(|data| data.get_temp(id))?;
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            ui.data_mut(|data| data.remove::<f32>(id));
            return None;
        }
        by += match frame.o {
            Orientation::Horizontal => response.drag_delta().x,
            Orientation::Vertical => response.drag_delta().y,
        };
        let along = (at + by).clamp(0.0, frame.len() as f32);
        if response.drag_stopped() {
            ui.data_mut(|data| data.remove::<f32>(id));
            let there = Viewport::new(frame.len()).and_then(|vp| view.tick_at_px(along.into(), vp, Rounding::NearestEven).ok());
            if let Some(there) = there.filter(|_| by.abs() > f32::EPSILON) {
                self.ask(change(entry, ScriptEntryChangeOwned::Move(EntryPlace::Moment(time(there)))));
            }
            return None;
        }
        ui.data_mut(|data| data.insert_temp(id, by));
        Some(along)
    }
}

/// The run that `entry` started last.
fn run_of(entry: &ScriptEntryInfoOwned) -> Option<ScriptRunId> {
    match entry.state {
        ScriptEntryStateOwned::Running(run)
        | ScriptEntryStateOwned::Ran(run)
        | ScriptEntryStateOwned::Stopped(run)
        | ScriptEntryStateOwned::Failed { run, .. } => Some(run),
        _ => None,
    }
}

/// Whether `run` of `entry` still goes on.
pub(crate) fn runs(entry: &ScriptEntryInfoOwned, run: ScriptRunId) -> bool {
    entry.state == ScriptEntryStateOwned::Running(run)
}

/// Which look one flag of several shows: the one a person looks for first is the highest.
const fn rank(look: Look) -> u8 {
    match look {
        Look::Quiet => 0,
        Look::Went => 1,
        Look::Warns => 2,
        Look::Runs => 3,
        Look::Fails => 4,
    }
}

/// A line across `frame` at `along`.
pub(super) fn pole(painter: &Painter, frame: &Frame, along: f64, stroke: Stroke) {
    painter.line_segment([frame.sharp(along, 0.0), frame.sharp(along, frame.thick())], stroke);
}

/// The card over a flag of `entries`, with what the only one printed last.
fn tip(ui: &mut Ui, theme: &Theme, (entries, switch): (&[&ScriptEntryInfoOwned], EntriesSwitch), output: Option<&str>) {
    ui.set_max_width(TIP_PX);
    let mut card = Card::new(ui, theme);
    let at = |entry: &ScriptEntryInfoOwned| start(entry).map(|at| when(Tick(at.raw()))).unwrap_or_default();
    if let [entry] = entries {
        let (word, _) = word(entry, switch);
        card.title(name(entry), eventfull_view::card::Mark::None, &word);
        card.line(&format!("at {}", at(entry)));
        if let Some(why) = why(entry) {
            card.text(&why);
        }
        if let Some(late) = entry.late {
            card.line(&format!("started {late:#} after its time"));
        }
        if let Some(output) = output {
            card.text(&format!("Printed last: {output}"));
        }
        card.note("double click to edit it, drag to move it, Delete takes it away, right click for more");
        return;
    }
    card.title(&format!("{} scripts", entries.len()), eventfull_view::card::Mark::None, "");
    for entry in entries.iter().take(LISTED_MAX) {
        card.text(&format!("{}, {}", name(entry), word(entry, switch).0));
        card.line(&at(entry));
    }
    if entries.len() > LISTED_MAX {
        card.note(&format!("and {} later ones, in the menu", entries.len() - LISTED_MAX));
    }
    card.note("zoom in to part them, right click for each");
}
