//! The lane of the scripts: a flag at each one's time with its name and how it went, and a line there over the lanes.

use crate::flags::{self, Look, Spot, name, spots, start, why, word};
use crate::menu::{change, of_flag, when};
use crate::play::time;
use crate::track::{Ask, Left, Shared, lock};
use egui::{Align2, Key, Modifiers, Painter, PointerButton, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, vec2};
use eventfull_time::Rounding;
use eventfull_timeline::card::Card;
use eventfull_timeline::cut;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::lane_view::{LaneView, ViewCx, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::LaneAction;
use eventfull_view::{Orientation, ViewState, Viewport};
use std::sync::Arc;
use sw_capture::Tick;
use sw_script_api::{
    EntriesSwitch, EntryListOwned, EntryPlace, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptRunId,
};
use ve_theme::icons::{Icon, IconImage};
use ve_theme::{ActionButton, Tokens};

/// What the lane is called.
pub const SCRIPTS_LANE: &str = "Scripts";
/// Room over a row and under it, in points.
const PAD_PX: f32 = 2.0;
/// The lane's width where time runs down, in points: a flag's words run across it.
const COLUMN_PX: f32 = 170.0;
/// Room about a flag's sign and words, in points.
const FLAG_PAD_PX: f32 = 4.0;
/// The side of a flag's sign, in points.
const SIGN_PX: f32 = 14.0;
/// The least room of a flag, in points along time: a sign and a short name.
const FLAG_MIN_PX: f32 = 84.0;
/// The widest the card over a flag gets, in points.
const TIP_PX: f32 = 340.0;
/// Most scripts the card over several lists; the menu lists all.
const LISTED_MAX: usize = 8;

/// The ids of the lane's own entries in its menu.
const SWITCH: &str = "scripts.on";
const STOP: &str = "scripts.stop";
const SHOW: &str = "scripts.show";

/// The scripts of a project as a view lane.
pub(crate) struct ScriptsLane {
    shared: Shared,
}

/// What stands over the flags while play starts none of them: what is so, a button, what it does.
type Banner = (String, &'static str, &'static str, Ask);

fn banner(list: &EntryListOwned) -> Option<Banner> {
    let count = list.entries.iter().filter(|entry| entry.is_on).count();
    let (scripts, are) = if count == 1 {
        ("1 script".to_owned(), "is")
    } else {
        (format!("{count} scripts"), "are")
    };
    Some(match list.switch {
        EntriesSwitch::On | EntriesSwitch::Unknown(_) => return None,
        EntriesSwitch::Foreign => (
            format!("{scripts} came with this project and {are} off"),
            "Show what they do",
            "Lists what the scripts do. Nothing runs until you agree there",
            Ask::Show,
        ),
        EntriesSwitch::Off => (
            "Off: play starts no script".to_owned(),
            "Switch on",
            "Play starts the scripts again",
            Ask::Switch(true),
        ),
        EntriesSwitch::Circling { .. } => (
            "Off: the scripts started each other over and over".to_owned(),
            "Switch on",
            "Play starts the scripts again. One of them plays from before its own place",
            Ask::Switch(true),
        ),
    })
}

impl ScriptsLane {
    pub(crate) const fn new(shared: Shared) -> Self {
        Self { shared }
    }

    fn list(&self) -> Option<Arc<EntryListOwned>> {
        lock(&self.shared).list.clone()
    }

    fn ask(&self, ask: Ask) {
        lock(&self.shared).ask = Some(ask);
    }

    /// Draws the flag at `spot` for `entries`, in the row at `across` of `frame`, and takes the pointer and keys on it.
    fn flag(&self, ui: &Ui, (cx, view, frame): (&ViewCx<'_>, &ViewState, &Frame), (spot, across): (&Spot, f32), list: &EntryListOwned) {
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

    /// Draws what stands above the flags of `list`, and tells where they begin.
    fn top(&self, ui: &mut Ui, (cx, frame): (&ViewCx<'_>, &Frame), list: &EntryListOwned) -> f32 {
        let Some(banner) = banner(list) else { return PAD_PX };
        self.show_banner(ui, (cx, frame), banner);
        let row_px = cx.theme.sizes.comment_row_px;
        if frame.o == Orientation::Horizontal && frame.thick() >= 2.0 * row_px {
            PAD_PX + row_px
        } else {
            PAD_PX
        }
    }

    /// Draws `banner` in the row at the lane's near edge.
    fn show_banner(&self, ui: &mut Ui, (cx, frame): (&ViewCx<'_>, &Frame), (text, button, does, ask): Banner) {
        let row_px = cx.theme.sizes.comment_row_px;
        let row = match frame.o {
            Orientation::Horizontal => frame.rect(0.0, frame.len(), PAD_PX, PAD_PX + row_px),
            Orientation::Vertical => frame.rect(0.0, f64::from(row_px), PAD_PX, frame.thick()),
        };
        let row = row.with_min_x(row.left() + FLAG_PAD_PX);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(layout));
        ui.colored_label(cx.theme.colors.ink2, text);
        if ui.add(ActionButton::new(button, does)).clicked() {
            self.ask(ask);
        }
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
fn pole(painter: &Painter, frame: &Frame, along: f64, stroke: Stroke) {
    painter.line_segment([frame.sharp(along, 0.0), frame.sharp(along, frame.thick())], stroke);
}

/// The lines of the entries of `list` at `places` over all lanes, past the clip of their own.
fn poles(ui: &Ui, (theme, area): (&Theme, &Frame), list: &EntryListOwned, places: &[(usize, f32)]) {
    let over = Painter::new(ui.ctx().clone(), ui.layer_id(), area.rect);
    for (n, at) in places {
        let look = list.entries.get(*n).map_or(Look::Quiet, |entry| word(entry, list.switch).1);
        let line = Stroke::new(theme.sizes.hairline_px, look.colour(theme).gamma_multiply(0.6));
        pole(&over, area, f64::from(*at), line);
    }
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

impl LaneView for ScriptsLane {
    fn name(&self) -> &str {
        SCRIPTS_LANE
    }

    fn place(&self) -> ViewPlace {
        ViewPlace { pinned: true, ..ViewPlace::default() }
    }

    fn across_px(&self, theme: &Theme, o: Orientation) -> f32 {
        let rows = if self.list().is_some_and(|list| banner(&list).is_some()) {
            2.0
        } else {
            1.0
        };
        match o {
            Orientation::Horizontal => rows * theme.sizes.comment_row_px + 2.0 * PAD_PX,
            Orientation::Vertical => COLUMN_PX,
        }
    }

    fn takes_pointer(&self) -> bool {
        true
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        let Some(list) = self.list() else { return };
        let theme = cx.theme;
        let frame = |rect| Frame { rect, o: cx.orientation, k: 1.0, pixels: PixelGrid::POINTS };
        let own = frame(cx.rect);
        let edge = [own.pt(0.0, own.thick()), own.pt(own.len(), own.thick())];
        ui.painter().line_segment(edge, Stroke::new(theme.sizes.hairline_px, theme.colors.line));
        let along = |entry: &ScriptEntryInfoOwned| {
            let offset = cx.axis.offset_of(view.clock(), Tick(start(entry)?.raw()))?;
            let is_off = offset.get() < cx.axis.start().get() || offset.get() > cx.axis.end().get();
            (!is_off).then(|| cx.axis.along_clamped(offset) as f32)
        };
        let places: Vec<_> = list.entries.iter().enumerate().filter_map(|(n, entry)| Some((n, along(entry)?))).collect();
        poles(ui, (theme, &frame(cx.lanes_area)), &list, &places);
        let least = match cx.orientation {
            Orientation::Horizontal => FLAG_MIN_PX,
            Orientation::Vertical => theme.sizes.comment_row_px,
        };
        let across = self.top(ui, (cx, &own), &list);
        for spot in spots(&places, (own.len() as f32, least)) {
            self.flag(ui, (cx, view, &own), (&spot, across), &list);
        }
        if places.is_empty() && cx.orientation == Orientation::Horizontal {
            let hint = format!("No script in this window, {} outside it", list.entries.len());
            let at = own.rect.left_center() + vec2(2.0 * FLAG_PAD_PX, (across - PAD_PX) / 2.0);
            ui.painter().text(at, Align2::LEFT_CENTER, hint, theme.ui_font(), theme.colors.ink3);
        }
    }

    fn actions(&self) -> Vec<LaneAction> {
        let left = lock(&self.shared);
        let Some(list) = &left.list else { return Vec::new() };
        let is_on = list.switch == EntriesSwitch::On;
        let runs = list
            .entries
            .iter()
            .any(|entry| matches!(entry.state, ScriptEntryStateOwned::Running(_) | ScriptEntryStateOwned::Waiting));
        let off = |why: &'static str| left.no_scripts.unwrap_or(why).to_owned();
        let entry = |id: &str, (label, hover): (&str, &str)| LaneAction {
            id: id.to_owned(),
            label: label.to_owned(),
            hover: hover.to_owned(),
            ..LaneAction::default()
        };
        vec![
            LaneAction {
                checked: Some(is_on),
                off: left.no_scripts.map(str::to_owned),
                ..entry(
                    SWITCH,
                    ("Play starts scripts", "Off, play goes past all of them. It is so until the project closes"),
                )
            },
            LaneAction {
                off: (!runs).then(|| off("none of them runs")),
                ..entry(STOP, ("Stop all", "Stops every script that the timeline started"))
            },
            entry(SHOW, ("Show what they do", "Lists what the scripts do when play starts them")),
        ]
    }

    fn act(&mut self, id: &str, _view: &mut ViewState) {
        let switch = self.list().map(|list| list.switch);
        self.ask(match id {
            SWITCH if switch == Some(EntriesSwitch::Foreign) => Ask::Show,
            SWITCH => Ask::Switch(switch != Some(EntriesSwitch::On)),
            STOP => Ask::StopAll,
            SHOW => Ask::Show,
            _ => return,
        });
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        card.text("Each starts when play crosses it. Moving the cursor or jumping past one starts nothing.");
        card.text("A right click on a lane puts another there.");
        if self.list().is_some_and(|list| list.more) {
            card.note("The project holds more than the timeline runs; the last ones do not start");
        }
    }

    fn overview(&mut self, painter: &Painter, theme: &Theme, (rect, o): (Rect, Orientation), run: eventfull_time::TickSpan) {
        let Some(list) = self.list() else { return };
        let frame = Frame { rect, o, k: 1.0, pixels: PixelGrid::POINTS };
        let (from, len) = (run.start().0 as f64, (run.end().0 as f64 - run.start().0 as f64).max(1.0));
        for entry in list.entries.iter() {
            let Some(at) = start(entry) else { continue };
            let share = (at.raw() as f64 - from) / len;
            if (0.0..=1.0).contains(&share) {
                let look = flags::word(entry, list.switch).1;
                pole(painter, &frame, share * frame.len(), Stroke::new(theme.sizes.hairline_px, look.colour(theme)));
            }
        }
    }
}

impl Left {
    /// What the pointer is on asks for the last line of this run, once.
    pub(crate) fn wants_output(&mut self) -> Option<ScriptRunId> {
        self.hovered.take()
    }
}
