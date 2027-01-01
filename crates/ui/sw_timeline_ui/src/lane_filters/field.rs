//! The field of a lane's filter (TL-380), under the lane's head. The lane follows what is typed after a short rest; a text that is
//! no filter leaves the last one that was. The session keeps the text once the field loses the keyboard or closes, so typing is one
//! step to undo. Enter closes the field, and so does Esc.
//!
//! The same field asks for the range of a filter track (TL-265): the lane stays as it is, and Enter starts the track.

use super::calls::{Call, Change};
use super::known::{Answer, Goal};
use egui::{Area, Context, Frame, Order, Pos2, Rect, ScrollArea, Ui};
use std::time::Duration;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_filter_ui::{Asking, FilterLine, Name};
use sw_lane_filter::TriedFilter;
use ve_theme::{Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// What the field is to a screen reader.
const LABEL: &str = "Lane filter";
/// How long the text rests before the lane follows it.
const REST: Duration = Duration::from_millis(300);
/// The width of the field, in points.
const WIDTH_PX: f32 = 420.0;
/// The height of the list of all names, in points; it scrolls.
const NAMES_HEIGHT_MAX: f32 = 200.0;
const ABOUT: &str = "Dims what does not match: id == 0x123 && length > 4, port in [80, 443], !extended. Packets also take the filters of the Packets panel. The lane follows as you type. Enter closes the field, Esc too; an empty text takes the filter off. Tab writes the name offered first, the arrow keys choose another.";

/// What the field for a new track is to a screen reader.
const TRACK_LABEL: &str = "Range of the new track";
const TRACK_ABOUT: &str = "Copies the events whose field is in a range to a track of their own under this lane, which stays as it is: length > 4, id >= 0x100 && id <= 0x10F. One field with a lower bound, an upper bound or both. Enter starts the track, Esc closes the field. Tab writes the name offered first, the arrow keys choose another.";

/// The field while it is open.
pub(super) struct Field {
    pub(super) lane: LaneTrack,
    pub(super) goal: Goal,
    line: FilterLine,
    /// The text of the last frame.
    was: String,
    /// The text the lane shows; empty for none.
    shown: String,
    /// Has the lane show it, from the first key until the session is asked to keep it.
    tried: Option<TriedFilter>,
    /// When the text last changed, on egui's clock; `None` once the lane shows it.
    typed_at: Option<Duration>,
    /// Why the session refused the text.
    refused: Option<String>,
}

/// What a frame of the field asks for.
pub(super) struct Asks {
    pub(super) change: Option<Change>,
    /// The filter to make a new track by.
    pub(super) track: Option<String>,
    pub(super) is_over: bool,
}

/// Where the field stands: under the head of its lane, within the lanes.
pub(super) struct Place {
    pub(super) at: Pos2,
    pub(super) within: Rect,
}

impl Field {
    /// The field for the filter of `lane` for `goal`, with `text` in it: the filter the lane has now, empty for none.
    pub(super) fn new((lane, goal): (LaneTrack, Goal), text: String) -> Self {
        Self {
            lane,
            goal,
            line: FilterLine::new(text.clone(), true),
            was: text.clone(),
            shown: text,
            tried: None,
            typed_at: None,
            refused: None,
        }
    }

    /// Says `why` the session did not take the text.
    pub(super) fn refuse(&mut self, why: String) {
        self.refused = Some(why);
        // the same text again is asked for again
        self.shown.clear();
    }

    /// Draws the field at `place`, with what its track offers.
    pub(super) fn show(&mut self, ui: &Ui, (commands, answer): (&Commands, Option<&Answer>), place: &Place) -> Asks {
        let id = ui.scope_id().with("sw-lane-filter");
        // under the list of names, which is in the foreground
        let area = Area::new(id).order(Order::Middle).fixed_pos(place.at).constrain_to(place.within);
        let shown = area.show(ui.ctx(), |ui| {
            let frame = Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH_PX.min(place.within.width()));
                self.contents(ui, commands, answer)
            });
            frame.inner
        });
        let (is_right, is_entered) = shown.inner;
        if self.goal == Goal::Track {
            self.was.clear();
            self.was.push_str(self.line.typed());
            let track = (is_entered && !self.was.trim().is_empty()).then(|| self.was.clone());
            return Asks { change: None, track, is_over: is_entered };
        }
        // a click on an example or a name in the field goes on writing
        let is_left = !self.line.has_keys(ui.ctx()) && !shown.response.contains_pointer();
        self.follow(ui.ctx(), commands, (is_right, is_entered || is_left));
        let change = if is_entered && self.was.trim().is_empty() {
            Some(self.cleared())
        } else if is_entered || is_left {
            self.kept()
        } else {
            None
        };
        Asks { change, track: None, is_over: is_entered }
    }

    /// Whether the person left with Esc. Call it before the timeline draws, which would clear the selection with it.
    pub(super) fn leaves(&mut self, ctx: &Context) -> bool {
        self.line.leaves(ctx)
    }

    /// Draws what is in the field; whether the text is a filter or empty, and whether it was entered.
    fn contents(&mut self, ui: &mut Ui, commands: &Commands, answer: Option<&Answer>) -> (bool, bool) {
        let offered = match answer {
            Some(Ok(offered)) => Some(offered),
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Warn, format!("The lane takes no filter: {why}"));
                None
            }
            None => {
                ui.muted_label("Reading what the lane can be filtered by\u{2026}");
                ui.ctx().request_repaint_after(REST);
                None
            }
        };
        let goal = self.goal;
        let check = |text: &str| match (offered, goal) {
            (Some(offered), Goal::Dim) if !text.trim().is_empty() => commands.check_filter(&offered.fields, text),
            (Some(offered), Goal::Track) if !text.trim().is_empty() => commands.check_filter_track(&offered.fields, text),
            _ => Ok(()),
        };
        let (label, hint, about) = match goal {
            Goal::Dim => (LABEL, "Filter, as id == 0x123", ABOUT),
            Goal::Track => (TRACK_LABEL, "A field and its range, as length > 4", TRACK_ABOUT),
        };
        let names: &[Name] = offered.map_or(&[], |offered| &offered.names);
        let asking = Asking { label, hint, about, names, unread: None, check: &check };
        let entered = self.line.ui(ui, &asking, |_, _| {});
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Warn, format!("The lane keeps the filter it had: {why}"));
        }
        let is_right = offered.is_some() && self.line.is_right(&asking);
        if let Some(offered) = offered {
            self.examples(ui, &offered.fields.examples());
            self.names(ui, names);
        }
        (is_right, entered.is_some() && offered.is_some())
    }

    /// Has the lane show the text once it rested, or at once where the person `is_done` with it. A wrong one leaves what it shows.
    fn follow(&mut self, ctx: &Context, commands: &Commands, (is_right, is_done): (bool, bool)) {
        let now = Duration::from_secs_f64(ctx.input(|input| input.time).max(0.0));
        if self.line.typed() != self.was {
            self.line.typed().clone_into(&mut self.was);
            self.typed_at = Some(now);
            self.refused = None;
        }
        let Some(typed_at) = self.typed_at else { return };
        let rested = now.saturating_sub(typed_at);
        if rested < REST && !is_done {
            ctx.request_repaint_after(REST - rested);
            return;
        }
        // an emptied line waits for Enter; the lane keeps what it has
        if !is_right || self.was.trim().is_empty() {
            return;
        }
        self.typed_at = None;
        if self.was != self.shown {
            self.tried = Some(commands.try_filter(self.lane.track, self.was.clone()));
            self.was.clone_into(&mut self.shown);
        }
    }

    /// The change that keeps what the lane shows since the person began to type: one step to undo for all of it.
    pub(super) fn kept(&mut self) -> Option<Change> {
        let tried = self.tried.take()?;
        let text = MaxLen::new(self.shown.clone()).ok()?;
        Some(Change { call: Call::Set(self.lane.track, text), tried: Some(tried) })
    }

    /// The change that takes the filter off; the lane shows what was tried until then.
    pub(super) fn cleared(&mut self) -> Change {
        Change { call: Call::Clear(self.lane.track), tried: self.tried.take() }
    }

    /// Texts of this lane, each written by a click.
    fn examples(&mut self, ui: &mut Ui, texts: &[String]) {
        if texts.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.muted_label("Such as");
            for text in texts {
                let example = ui.link(egui::RichText::new(text).monospace());
                let example = Tip::new("An example").text("A click writes it in place of the text.").show(example);
                if example.clicked() {
                    self.line.write(text.clone());
                }
            }
        });
    }

    /// Every name there is, under a fold.
    fn names(&mut self, ui: &mut Ui, names: &[Name]) {
        let header = format!("Fields to filter by ({})", names.len());
        let (header, clicked) = ve_basics::fold_rest(ui, "sw_timeline_ui-filter-names", header, |ui| {
            let mut clicked = None;
            ScrollArea::vertical().max_height(NAMES_HEIGHT_MAX).show(ui, |ui| {
                for name in names {
                    let row = ui.horizontal(|ui| {
                        let row = ui.link(egui::RichText::new(&name.text).monospace());
                        ui.muted_label(&name.about);
                        row
                    });
                    let tip = Tip::new(name.text.as_str()).text("A click writes it at the end of the text.");
                    if tip.show(row.inner).clicked() {
                        clicked = Some(name.text.clone());
                    }
                }
            });
            clicked
        });
        Tip::new("Fields to filter by")
            .text("Shows or hides the names that a filter of this lane takes")
            .show(header);
        if let Some(name) = clicked.flatten() {
            let typed = self.line.typed().trim_end();
            let text = if typed.is_empty() { name } else { format!("{typed} {name}") };
            self.line.write(text);
        }
    }
}
