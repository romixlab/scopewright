//! The field of a lane's filter (TL-380), under the lane's head. The lane follows what is typed after a short rest; a text that is
//! no filter leaves the last one that was. Enter closes the field, and so does Esc.

use super::calls::Call;
use super::known::Answer;
use egui::{Area, Context, Frame, Order, Pos2, Rect, ScrollArea, Ui};
use std::time::Duration;
use sw_api_types::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_filter_ui::{Asking, FilterLine, Name};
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

/// The field while it is open.
pub(super) struct Field {
    pub(super) lane: LaneTrack,
    line: FilterLine,
    /// The text of the last frame.
    was: String,
    /// The text the lane has, or was asked to take; empty for none.
    sent: String,
    /// When the text last changed, on egui's clock; `None` once the lane was asked to take it.
    typed_at: Option<Duration>,
    /// Why the session refused the text.
    refused: Option<String>,
}

/// What a frame of the field asks for.
#[derive(Default)]
pub(super) struct Asks {
    pub(super) call: Option<Call>,
    pub(super) is_over: bool,
}

/// Where the field stands: under the head of its lane, within the lanes.
pub(super) struct Place {
    pub(super) at: Pos2,
    pub(super) within: Rect,
}

impl Field {
    /// The field for the filter of `lane`, which has the filter `text` now; empty for none.
    pub(super) fn new(lane: LaneTrack, text: String) -> Self {
        Self {
            lane,
            line: FilterLine::new(text.clone(), true),
            was: text.clone(),
            sent: text,
            typed_at: None,
            refused: None,
        }
    }

    /// Says `why` the session did not take the text.
    pub(super) fn refuse(&mut self, why: String) {
        self.refused = Some(why);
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
        shown.inner
    }

    /// Whether the person left with Esc. Call it before the timeline draws, which would clear the selection with it.
    pub(super) fn leaves(&mut self, ctx: &Context) -> bool {
        self.line.leaves(ctx)
    }

    fn contents(&mut self, ui: &mut Ui, commands: &Commands, answer: Option<&Answer>) -> Asks {
        let offered = match answer {
            Some(Ok(offered)) => Some(offered),
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Warn, format!("The lane takes no filter: {why}"));
                None
            }
            None => {
                ui.muted_label("Reading what the lane can be filtered by...");
                ui.ctx().request_repaint_after(REST);
                None
            }
        };
        let check = |text: &str| match offered {
            Some(offered) if !text.trim().is_empty() => commands.check_filter(&offered.fields, text),
            _ => Ok(()),
        };
        let names: &[Name] = offered.map_or(&[], |offered| &offered.names);
        let asking = Asking {
            label: LABEL,
            hint: "Filter, as id == 0x123",
            about: ABOUT,
            names,
            unread: None,
            check: &check,
        };
        let entered = self.line.ui(ui, &asking, |_, _| {});
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Warn, format!("The lane keeps the filter it had: {why}"));
        }
        let is_right = offered.is_some() && self.line.is_right(&asking);
        if let Some(offered) = offered {
            self.examples(ui, &offered.fields.examples());
            self.names(ui, names);
        }
        let is_entered = entered.is_some() && offered.is_some();
        Asks {
            call: self.call(ui.ctx(), is_right, is_entered),
            is_over: is_entered,
        }
    }

    /// What the text asks of the session, once it rested or was entered.
    fn call(&mut self, ctx: &Context, is_right: bool, is_entered: bool) -> Option<Call> {
        let now = Duration::from_secs_f64(ctx.input(|input| input.time).max(0.0));
        if self.line.typed() != self.was {
            self.line.typed().clone_into(&mut self.was);
            self.typed_at = Some(now);
            self.refused = None;
        }
        if !is_entered {
            let rested = now.saturating_sub(self.typed_at?);
            if rested < REST {
                ctx.request_repaint_after(REST - rested);
                return None;
            }
        }
        // a text without an end to it yet waits; the lane keeps what it has
        if !is_right || (self.was.trim().is_empty() && !is_entered) {
            return None;
        }
        self.typed_at = None;
        if self.was == self.sent {
            return None;
        }
        self.was.clone_into(&mut self.sent);
        call_of(self.lane.track, &self.was)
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

/// The command that has the lane of `track` take `text`; `None` for a text longer than the field takes.
fn call_of(track: TrackId, text: &str) -> Option<Call> {
    if text.trim().is_empty() {
        return Some(Call::Clear(track));
    }
    MaxLen::new(text.to_owned()).ok().map(|text| Call::Set(track, text))
}
