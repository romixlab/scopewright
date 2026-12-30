//! The composer of a comment on an area (TL-364): it proposes a time, says where that comes from, and places nothing
//! before the person presses the button with the time.

use super::{Followed, followed, said, seconds};
use egui::{Align, Area, Context, Frame, Id, Key, Layout, Order, Rect, TextEdit, Ui, Vec2, vec2};
use sw_api::sw_session_api::COMMENT_MAX;
use sw_api_types::{EntryRef, ProposedTime, SessionTime, TargetOwned, TimeFrom, cut_list, cut_text};
use sw_commands::{AreaHold, Commands};
use sw_panels::{Api, Failed, Started};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Width of the composer, in points.
const WIDTH: f32 = 300.0;
/// How big the composer is before its first frame told, in points.
const FIRST_SIZE: Vec2 = vec2(320.0, 240.0);
/// Rows of text the field shows at first.
const ROWS: usize = 3;

/// The row that has the person pick a time.
const PICK: &str = "Pick on the timeline";
/// The main button while the person picks.
const PICKING: &str = "Click a time on the timeline";

/// Why the button is off without a project.
const NO_PROJECT: &str = "Open or record a project first: a comment is saved in it";
/// Why the button is off without a time.
const NO_TIME: &str = "No time is proposed: pick one on the timeline";
/// Why the button is off while the person picks.
const WAITS: &str = "The next click on a ruler or a lane sets the time";
/// Why the button is off without a text.
const NO_TEXT: &str = "Write the comment first";
/// Why the button is off for a text too long.
const TOO_LONG: &str = "A comment holds at most 4096 bytes: shorten it";
/// Why the button is off while the comment is being placed.
const ON_ITS_WAY: &str = "The comment is on its way";

/// A comment being written on an area, beside its drawing. It holds the area, so nothing forgets it meanwhile.
///
/// The window that shows the project's timeline asks [Self::is_picking] and gives the time clicked to [Self::pick]; it
/// draws a ghost pin at [Self::pin].
pub struct Composer {
    area: AreaHold,
    /// The bounds of the drawing in its window.
    drawing: Rect,
    commands: Commands,
    api: Api,
    text: String,
    /// Where the timeline stood as the composer opened, if it moved by itself: the times offered do not run on with it.
    followed: Option<Followed>,
    /// The times offered now, the one to propose first; none before the first frame.
    times: Vec<ProposedTime>,
    /// Where the person wants the time from; `None` for the first that is offered.
    chosen: Option<TimeFrom>,
    /// The time the person picked on the timeline.
    picked: Option<SessionTime>,
    is_picking: bool,
    /// The field gets the keyboard once.
    is_new: bool,
    placing: Started<EntryRef>,
    /// Why the project did not take the comment.
    refused: Option<String>,
}

/// What the person did in the composer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Did {
    /// The time is that of this source.
    Choose(TimeFrom),
    /// The next click on the timeline sets the time, or no longer does.
    TogglePicking,
    /// The comment is placed at this time.
    Place(SessionTime),
    /// No comment is made.
    Cancel,
}

impl Composer {
    /// A comment on `area`, whose outline is within `drawing` of its window. `api` calls the commands of `commands` on
    /// the window's connection.
    pub fn new(area: AreaHold, drawing: Rect, (commands, api): (Commands, Api)) -> Self {
        Self {
            area,
            drawing,
            commands,
            api,
            text: String::new(),
            followed: None,
            times: Vec::new(),
            chosen: None,
            picked: None,
            is_picking: false,
            is_new: true,
            placing: Started::with_max(1),
            refused: None,
        }
    }

    /// Whether the next click on a ruler or a lane of the project's timeline sets the time.
    pub fn is_picking(&self) -> bool {
        self.is_picking
    }

    /// The person clicked `at` on the timeline: that is the time now.
    pub fn pick(&mut self, at: SessionTime) {
        self.is_picking = false;
        self.picked = Some(at);
        self.chosen = Some(TimeFrom::Picked);
    }

    /// Where a ghost pin shows the time on the ruler; `None` without a time.
    pub fn pin(&self) -> Option<SessionTime> {
        self.time().map(|time| time.at)
    }

    /// Draws it in the window of `ctx`, beside the drawing; whether it is still open. It is over once the comment is
    /// placed or the person cancels.
    pub fn show(&mut self, ctx: &Context) -> bool {
        for placed in self.placing.poll() {
            match placed {
                Ok(_) => return false,
                Err(failure) => self.refused = Some(failure.to_string()),
            }
        }
        if !self.placing.is_empty() {
            ctx.request_repaint();
        }
        let area = &self.area.kept().area;
        if self.is_new {
            self.followed = area.project.and_then(|project| followed(ctx, project));
        }
        let moving = self.followed.map(|now| (now.cursor, now.visible));
        self.times = self.commands.proposed_times(area, moving);
        let id = Id::unique(("sw.area.comment", self.area.id().0));
        let size = ctx.memory(|memory| memory.area_rect(id)).map_or(FIRST_SIZE, |rect| rect.size());
        let at = ve_picture::beside(self.drawing, size, ctx.content_rect());
        let area = Area::new(id).order(Order::Foreground).fixed_pos(at).constrain_to(ctx.content_rect());
        let did = area.show(ctx, |ui| Frame::popup(ui.style()).show(ui, |ui| self.ui(ui)).inner).inner;
        let did = did.or_else(|| self.escaped(ctx));
        did.is_none_or(|did| self.follow(did))
    }

    /// Does what the person did; whether the composer is still open.
    fn follow(&mut self, did: Did) -> bool {
        match did {
            Did::Choose(from) => {
                self.chosen = Some(from);
                self.is_picking = false;
            }
            Did::TogglePicking => self.is_picking = !self.is_picking,
            Did::Place(at) => self.place(at),
            Did::Cancel => return false,
        }
        true
    }

    /// What Escape does: it ends the picking, then closes a composer with nothing written. A text is lost by Cancel
    /// alone.
    fn escaped(&self, ctx: &Context) -> Option<Did> {
        if !ctx.input(|input| input.key_pressed(Key::Escape)) {
            return None;
        }
        if self.is_picking {
            return Some(Did::TogglePicking);
        }
        self.text.trim().is_empty().then_some(Did::Cancel)
    }

    /// The time the button places the comment at.
    fn time(&self) -> Option<ProposedTime> {
        let picked = self.picked.map(|at| ProposedTime { at, from: TimeFrom::Picked });
        let mut all = self.times.iter().copied().chain(picked);
        all.clone().find(|time| Some(time.from) == self.chosen).or_else(|| all.next())
    }

    /// Asks the project for the comment at `at`.
    fn place(&mut self, at: SessionTime) {
        let targets = cut_list([TargetOwned::Area { area: self.area.id(), at: Some(at) }]);
        // the button is off for a longer one
        let text = cut_text(self.text.trim());
        let call = move |caller: sw_api::Caller| async move {
            let cx = caller.cx();
            let placed = caller.session().threads().comment(&cx, targets, text, cut_list([])).await;
            placed.map_err(Failed::from)
        };
        self.refused = None;
        // refused while one is on its way, when the button is off anyway
        self.placing.start(|| sw_panels::spawn(&self.api, "area.comment", call)).ok();
    }

    fn ui(&mut self, ui: &mut Ui) -> Option<Did> {
        ui.set_width(WIDTH);
        let title = self.area.kept().area.about.title.as_str();
        let heading = if title.is_empty() {
            "Comment on the window".to_owned()
        } else {
            format!("Comment on {title}")
        };
        ui.strong(heading);
        let field = TextEdit::multiline(&mut self.text)
            .hint_text("What do you see here?")
            .desired_rows(ROWS)
            .interactive(self.placing.is_empty());
        let field = ui.add(field.desired_width(f32::INFINITY));
        if std::mem::take(&mut self.is_new) {
            field.request_focus();
        }
        let time = self.time();
        if let Some(time) = time {
            ui.muted_label(format!("{}, {}", seconds(time.at), said(time.from)));
        }
        let chosen = self.time_rows(ui, time);
        if let Some(why) = &self.refused {
            notice(ui, Tone::Crit, format!("Not placed: {why}"));
        }
        self.buttons(ui, time).or(chosen)
    }

    /// The times offered, a row each, and the one that picks another.
    fn time_rows(&self, ui: &mut Ui, time: Option<ProposedTime>) -> Option<Did> {
        let mut did = None;
        let picked = self.picked.map(|at| ProposedTime { at, from: TimeFrom::Picked });
        for offered in self.times.iter().copied().chain(picked) {
            let is_on = !self.is_picking && time == Some(offered);
            let row = ui.radio(is_on, format!("{}: {}", named(offered.from), seconds(offered.at)));
            let row = Tip::new(named(offered.from))
                .text("Places the comment at this time once you press the button")
                .show(row);
            if row.clicked() {
                did = Some(Did::Choose(offered.from));
            }
        }
        // the project's timeline is where a time is picked
        ui.add_enabled_ui(self.area.kept().area.project.is_some(), |ui| {
            let row = Tip::new(PICK).text("The next click on a ruler or a lane sets the time. Esc stops it");
            let row = row.off_because(self.area.kept().area.project.is_none().then_some(NO_PROJECT));
            if row.show(ui.radio(self.is_picking, PICK)).clicked() {
                did = Some(Did::TogglePicking);
            }
        });
        did
    }

    /// Cancel, and the button that carries the time.
    fn buttons(&self, ui: &mut Ui, time: Option<ProposedTime>) -> Option<Did> {
        let mut did = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = match time {
                _ if self.is_picking => PICKING.to_owned(),
                Some(time) => format!("Comment at {}", seconds(time.at)),
                None => "Comment".to_owned(),
            };
            let place = ActionButton::new(label, "Saves the comment in the project at this time, with the picture and what lay under it");
            if ui.add(place.primary().disabled_because(self.off(time))).clicked()
                && let Some(time) = time
            {
                did = Some(Did::Place(time.at));
            }
            let cancel = ActionButton::new("Cancel", "Makes no comment; what you wrote is lost");
            let sent = (!self.placing.is_empty()).then_some(ON_ITS_WAY);
            if ui.add(cancel.disabled_because(sent)).clicked() {
                did = Some(Did::Cancel);
            }
        });
        did
    }

    /// Why no comment can be placed now.
    fn off(&self, time: Option<ProposedTime>) -> Option<&'static str> {
        let text = self.text.trim();
        if self.area.kept().area.project.is_none() {
            Some(NO_PROJECT)
        } else if !self.placing.is_empty() {
            Some(ON_ITS_WAY)
        } else if self.is_picking {
            Some(WAITS)
        } else if time.is_none() {
            Some(NO_TIME)
        } else if text.is_empty() {
            Some(NO_TEXT)
        } else if text.len() > COMMENT_MAX {
            Some(TOO_LONG)
        } else {
            None
        }
    }
}

/// The row of a time from `from`.
fn named(from: TimeFrom) -> &'static str {
    match from {
        TimeFrom::Drawing => "At the part you drew over",
        TimeFrom::Told => "At the rows you drew around",
        TimeFrom::Cursor => "At the cursor",
        TimeFrom::Shown => "In the middle of the timeline",
        TimeFrom::Picked => "At the time you picked",
        TimeFrom::Unknown(_) => "At another time",
    }
}
