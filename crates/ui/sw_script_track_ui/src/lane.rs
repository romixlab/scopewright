//! The lane of the scripts: a flag at each one's time or a bar over its span, with its name and how it went, and lines there
//! over the lanes.

mod drag;
mod flag;

use crate::checks;
use crate::flags::{self, Look, Place, ROWS_MAX, Told, spots, start, stretch};
use crate::track::{Ask, Left, Shared, lock};
use egui::{Align2, Painter, Rect, Stroke, Ui, vec2};
use eventfull_timeline::card::Card;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::lane_view::{LaneView, ViewCx, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::LaneAction;
use eventfull_view::{Orientation, ViewState};
use flag::{FLAG_PAD_PX, pole};
use std::ops::Range;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_capture::Tick;
use sw_script_api::{ChecksOwned, EntriesSwitch, EntryListOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptRunId};
use ve_theme::ActionButton;

pub(crate) use flag::runs;

/// What the lane is called.
pub const SCRIPTS_LANE: &str = "Scripts";
/// Room over a row and under it, in points.
const PAD_PX: f32 = 2.0;
/// The lane's width where time runs down, in points: a flag's words run across it.
const COLUMN_PX: f32 = 170.0;
/// The least room of a flag, in points along time: a sign and a short name.
const FLAG_MIN_PX: f32 = 84.0;

/// The ids of the lane's own entries in its menu.
const SWITCH: &str = "scripts.on";
const STOP: &str = "scripts.stop";
const SHOW: &str = "scripts.show";

/// Where `entry` starts and ends: the same time for one at a time; `None` off the timeline.
fn ends(entry: &ScriptEntryInfoOwned) -> Option<(SessionTime, SessionTime)> {
    let start = start(entry)?;
    Some((start, stretch(entry).map_or(start, |range| range.end)))
}

/// How many rows the entries take that stand in the rows `of`.
fn rows_of(of: &[usize]) -> usize {
    of.iter().max().map_or(1, |last| last + 1).min(ROWS_MAX)
}

/// The rows of the lane as they are shown, in points across it.
struct Rows {
    count: usize,
    /// Where the first begins.
    top: f32,
    /// How much each takes.
    each: f32,
}

impl Rows {
    /// Those of the `wanted` rows that fit under `top` in `own`, one at least.
    fn fit((theme, own): (&Theme, &Frame), top: f32, wanted: usize) -> Self {
        let room = own.thick() - top;
        match own.o {
            Orientation::Horizontal => {
                let each = theme.sizes.comment_row_px;
                let fit = (room / each).floor().max(1.0) as usize;
                Self { count: wanted.min(fit), top, each }
            }
            Orientation::Vertical => Self { count: wanted, top, each: room / wanted as f32 },
        }
    }

    fn across(&self, row: usize) -> Range<f32> {
        let start = self.top + row as f32 * self.each;
        start..start + self.each
    }
}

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
            "Off: no script starts".to_owned(),
            "Switch on",
            "Play and recordings start the scripts again",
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

    fn checks(&self) -> Option<Arc<ChecksOwned>> {
        lock(&self.shared).checks.clone()
    }

    /// What tells how the entries of `list` stand, with what the `checks` found.
    fn told<'a>(&self, list: &EntryListOwned, checks: Option<&'a ChecksOwned>) -> Told<'a> {
        let left = lock(&self.shared);
        Told {
            switch: list.switch,
            checks,
            is_agreed: left.is_agreed,
            records: left.records,
        }
    }

    fn ask(&self, ask: Ask) {
        lock(&self.shared).ask = Some(ask);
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

/// The lines of the entries of `list` at `places` over all lanes, past the clip of their own.
fn poles(ui: &Ui, (theme, area): (&Theme, &Frame), (list, told): (&EntryListOwned, Told<'_>), places: &[Place]) {
    let over = Painter::new(ui.ctx().clone(), ui.layer_id(), area.rect);
    let len = area.len() as f32;
    for Place { n, from, to } in places {
        let look = list.entries.get(*n).map_or(Look::Quiet, |entry| told.word(entry).1);
        let line = Stroke::new(theme.sizes.hairline_px, look.colour(theme, ui.ctx()).gamma_multiply(0.6));
        if to <= from {
            pole(&over, area, f64::from(*from), line);
            continue;
        }
        // an end that the window cuts off is not there
        for end in [from, to].into_iter().filter(|end| **end > 0.0 && **end < len) {
            pole(&over, area, f64::from(*end), line);
        }
    }
}

impl LaneView for ScriptsLane {
    fn name(&self) -> &str {
        SCRIPTS_LANE
    }

    fn place(&self) -> ViewPlace {
        ViewPlace { pinned: true, ..ViewPlace::default() }
    }

    fn across_px(&self, theme: &Theme, o: Orientation) -> f32 {
        let list = self.list();
        let rows = list.as_ref().map_or(1, |list| rows_of(&flags::rows(&list.entries))) as f32;
        let top = if list.is_some_and(|list| banner(&list).is_some()) {
            1.0
        } else {
            0.0
        };
        match o {
            Orientation::Horizontal => (top + rows) * theme.sizes.comment_row_px + 2.0 * PAD_PX,
            Orientation::Vertical => COLUMN_PX * f32::midpoint(1.0, rows),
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
        let place = |(n, entry): (usize, &ScriptEntryInfoOwned)| {
            let (start, end) = ends(entry)?;
            let offset = |at: SessionTime| cx.axis.offset_of(view.clock(), Tick(at.raw()));
            let (start, end) = (offset(start)?, offset(end)?);
            let is_off = end.get() < cx.axis.start().get() || start.get() > cx.axis.end().get();
            let along = |offset| cx.axis.along_clamped(offset) as f32;
            (!is_off).then(|| Place { n, from: along(start), to: along(end) })
        };
        let places: Vec<_> = list.entries.iter().enumerate().filter_map(place).collect();
        let checks = self.checks();
        let told = self.told(&list, checks.as_deref());
        poles(ui, (theme, &frame(cx.lanes_area)), (&list, told), &places);
        let least = match cx.orientation {
            Orientation::Horizontal => FLAG_MIN_PX,
            Orientation::Vertical => theme.sizes.comment_row_px,
        };
        let across = self.top(ui, (cx, &own), &list);
        let of = flags::rows(&list.entries);
        let shown = Rows::fit((theme, &own), across, rows_of(&of));
        for row in 0..shown.count {
            // a lane made too low for its rows joins the rest into the last
            let is_here = |place: &Place| of.get(place.n).is_some_and(|n| (*n).min(shown.count - 1) == row);
            let here = places.iter().copied().filter(is_here);
            for spot in spots(here, (own.len() as f32, least)) {
                self.flag(ui, (cx, view, &own), (&spot, &shown.across(row), least), (&list, told));
            }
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
        let goes_on = |entry: &ScriptEntryInfoOwned| {
            use ScriptEntryStateOwned::{Armed, Running, Waiting};
            matches!(entry.state, Running(_) | Waiting | Armed { .. })
        };
        let runs = list.entries.iter().any(goes_on);
        let off = |why: &'static str| left.no_scripts.unwrap_or(why).to_owned();
        let entry = |id: &str, (label, hover): (&str, &str)| LaneAction {
            id: id.to_owned(),
            label: label.to_owned(),
            hover: hover.to_owned(),
            ..LaneAction::default()
        };
        let mut entries = vec![
            LaneAction {
                checked: Some(is_on),
                off: left.no_scripts.map(str::to_owned),
                ..entry(
                    SWITCH,
                    (
                        "Play starts scripts",
                        "Off, neither play nor a recording starts one. It is so until the project closes",
                    ),
                )
            },
            LaneAction {
                off: (!runs).then(|| off("none of them runs")),
                ..entry(STOP, ("Stop all", "Stops every script that the timeline started"))
            },
            entry(SHOW, ("Show what they do", "Lists what the scripts do when play or a recording starts them")),
        ];
        entries.extend(checks::of_lane(left.checks.as_deref(), left.no_scripts));
        entries
    }

    fn act(&mut self, id: &str, _view: &mut ViewState) {
        let switch = self.list().map(|list| list.switch);
        self.ask(match id {
            SWITCH if switch == Some(EntriesSwitch::Foreign) => Ask::Show,
            SWITCH => Ask::Switch(switch != Some(EntriesSwitch::On)),
            STOP => Ask::StopAll,
            SHOW => Ask::Show,
            _ => match checks::act(id) {
                Some(asked) => asked,
                None => return,
            },
        });
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        card.text("Each starts when play crosses it. Moving the cursor or jumping past one starts nothing.");
        card.text("One over a span starts as play enters it and ends as play leaves it.");
        card.text("One set to run while recording starts with a recording and ends with it.");
        card.text("A right click on a lane or a selected span puts another there.");
        if self.list().is_some_and(|list| list.more) {
            card.note("The project holds more than the timeline runs; the last ones do not start");
        }
    }

    fn overview(&mut self, painter: &Painter, theme: &Theme, (rect, o): (Rect, Orientation), run: eventfull_time::TickSpan) {
        let Some(list) = self.list() else { return };
        let checks = self.checks();
        let told = self.told(&list, checks.as_deref());
        let frame = Frame { rect, o, k: 1.0, pixels: PixelGrid::POINTS };
        let (from, len) = (run.start().0 as f64, (run.end().0 as f64 - run.start().0 as f64).max(1.0));
        for entry in list.entries.iter() {
            let Some((start, end)) = ends(entry) else { continue };
            let line = Stroke::new(theme.sizes.hairline_px, told.word(entry).1.colour(theme, painter.ctx()));
            let [start, end] = [start, end].map(|at| (at.raw() as f64 - from) / len);
            if (0.0..=1.0).contains(&start) {
                pole(painter, &frame, start * frame.len(), line);
            }
            let [start, end] = [start, end].map(|share| share.clamp(0.0, 1.0) * frame.len());
            if end > start {
                painter.line_segment([frame.pt(start, frame.thick() / 2.0), frame.pt(end, frame.thick() / 2.0)], line);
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
