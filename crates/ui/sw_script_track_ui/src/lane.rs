//! The lane of the scripts: a flag at each one's time with its name and how it went, and a line there over the lanes.

mod flag;

use crate::flags::{self, Look, spots, start, word};
use crate::track::{Ask, Left, Shared, lock};
use egui::{Align2, Painter, Rect, Stroke, Ui, vec2};
use eventfull_timeline::card::Card;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::lane_view::{LaneView, ViewCx, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::LaneAction;
use eventfull_view::{Orientation, ViewState};
use flag::{FLAG_PAD_PX, pole};
use std::sync::Arc;
use sw_capture::Tick;
use sw_script_api::{EntriesSwitch, EntryListOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptRunId};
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
fn poles(ui: &Ui, (theme, area): (&Theme, &Frame), list: &EntryListOwned, places: &[(usize, f32)]) {
    let over = Painter::new(ui.ctx().clone(), ui.layer_id(), area.rect);
    for (n, at) in places {
        let look = list.entries.get(*n).map_or(Look::Quiet, |entry| word(entry, list.switch).1);
        let line = Stroke::new(theme.sizes.hairline_px, look.colour(theme).gamma_multiply(0.6));
        pole(&over, area, f64::from(*at), line);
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
