//! A frame of the view: the head with the views, the robot, the list of its joints, and the foot.

use crate::ghosts::Ghosts;
use crate::joints::{Did, Joints, Shown, link};
use crate::legend::Around;
use crate::model::{Ask, Model};
use crate::picking::Picking;
use crate::rows::{Foot, row_of_part};
use crate::scene::{Built, colours_of, marks, tints_of};
use crate::shown::Extras;
use crate::wizard::{Done, Reads, Wizard};
use crate::words;
use egui::{Rect, RichText, ScrollArea, Ui, UiBuilder, vec2};
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_commands::{Commands, Posed};
use sw_panels::puck::Seat;
use sw_panels::{Api, Home};
use sw_robot::Robot;
use sw_timeline_ui::LanePointer;
use ve_spacemouse::Nav;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ve_view3d::{Part, Pick, View3d, ViewPreset};

/// How wide the list of the joints is, in points.
const LIST_WIDTH: f32 = 290.0;
/// The least room of the robot beside the list, in points; in a narrower tile the list is under it.
const ROOM_LEAST: f32 = 220.0;
/// The least height of the robot, in points.
const HEIGHT_LEAST: f32 = 60.0;
/// How high the list of what is not drawn is at most, in points.
const NOTES_HEIGHT: f32 = 100.0;
/// How high the foot is before it was drawn once, in points.
const FOOT: f32 = 60.0;

/// The size of a picture of a robot that was on no screen yet, in points.
#[cfg(not(target_arch = "wasm32"))]
const PICTURE: egui::Vec2 = vec2(640.0, 480.0);

/// What a layout saves of the view.
pub(crate) struct Saved<'a> {
    /// The list of the joints is folded away.
    pub(crate) is_list_shut: &'a mut bool,
    /// The setpoints show.
    pub(crate) is_setpoint_shown: &'a mut bool,
    /// The timelines have a lane with the robot in small pictures.
    pub(crate) is_row_shown: &'a mut bool,
}

/// The view on one pose set.
pub(crate) struct RobotPanel {
    commands: Commands,
    model: Model,
    view: View3d,
    /// The shapes that are in the view.
    built: Option<Arc<Built>>,
    joints: Joints,
    /// The wizard on one joint, in place of the list while it is open.
    wizard: Option<Wizard>,
    pointer: LanePointer,
    picking: Picking,
    ghosts: Ghosts,
    /// The arrows, the colours and the path.
    extras: Extras,
    /// The rows whose joints are selected, and why the selection does not read.
    selected: (Vec<usize>, Option<String>),
    /// The row that was pointed at in the last frame, in the list, by its part, by its lane or in another view.
    lit: Option<usize>,
    /// How high the foot was in the last frame, in points.
    foot: f32,
    /// The export windows, and the window they are in.
    #[cfg(not(target_arch = "wasm32"))]
    exports: (sw_export_ui::ExportWindows, Home),
    /// The row of small pictures on the timelines, and the project it is of; why it is not there.
    #[cfg(not(target_arch = "wasm32"))]
    row: (sw_api_types::SessionId, Option<Result<crate::row::ShownRow, String>>),
}

impl RobotPanel {
    /// The view on the pose set `name`, read through the `api` and the `commands` of its window, `home`.
    pub(crate) fn new((api, commands): (Api, Commands), name: String, home: &Home) -> Self {
        let mut view = home.render_state().as_ref().map_or_else(View3d::without_gpu, View3d::new);
        view.view(ViewPreset::Iso);
        #[cfg(not(target_arch = "wasm32"))]
        let row = (commands.focused(), None);
        Self {
            picking: Picking::new(api.clone(), commands.focused()),
            ghosts: Ghosts::new((api.clone(), commands.clone())),
            extras: Extras::default(),
            selected: (Vec::new(), None),
            model: Model::new((api, commands.clone()), name),
            commands,
            view,
            built: None,
            joints: Joints::default(),
            wizard: None,
            pointer: LanePointer::default(),
            lit: None,
            foot: FOOT,
            #[cfg(not(target_arch = "wasm32"))]
            exports: (sw_export_ui::ExportWindows::default(), home.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            row,
        }
    }

    /// Whether the project in front, which the view reads, is a demo.
    pub(crate) fn is_of_demo(&self) -> bool {
        self.commands.is_demo(self.commands.focused())
    }

    /// The view is in the window of `home` now.
    pub(crate) fn moved(&mut self, home: &Home) {
        self.view.moved(home.render_state().as_ref());
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.exports.1 = home.clone();
            // it draws on the GPU of the window it is in
            self.row.1 = None;
        }
    }

    /// What the frame of the tile says of the robot.
    pub(crate) fn stats(&self) -> Vec<(String, String)> {
        let rows = self.model.rows();
        let held = rows.len() - self.model.foot().missing.len().min(rows.len());
        vec![("joints with a value".to_owned(), format!("{held} of {}", rows.len()))]
    }

    /// Draws a frame.
    pub(crate) fn ui(&mut self, ui: &mut Ui, saved: Saved<'_>) {
        let Saved { is_list_shut, is_setpoint_shown, is_row_shown } = saved;
        let tokens = Tokens::of_ui(ui);
        let colours = colours_of(&tokens);
        let head = self.model.follow(ui.ctx(), colours);
        self.follow_wizard(ui.ctx(), head);
        let unread = self.picking.follow(ui.ctx(), self.model.project(), self.model.rows());
        self.selected = (self.picking.of(self.model.rows()), unread);
        self.ghosts.follow(ui.ctx(), (&self.model, head), *is_setpoint_shown);
        self.extras.follow((&self.model, &self.commands), head, &tokens);
        self.head(ui, (is_list_shut, is_row_shown), head);
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_row(*is_row_shown);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (windows, home) = &mut self.exports;
            windows.show(ui.ctx(), (self.model.api(), home));
        }
        let gap = ui.spacing().item_spacing.y;
        let height = (ui.available_height() - self.foot - gap).max(HEIGHT_LEAST);
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let (robot, list) = split(room, *is_list_shut);
        let pointed = ui.scope_builder(UiBuilder::new().max_rect(robot), |ui| self.robot(ui, &tokens)).inner;
        let did = list.map_or_else(Did::default, |list| ui.scope_builder(UiBuilder::new().max_rect(list), |ui| self.list(ui)).inner);
        self.point(ui.ctx(), pointed.or(did.pointed), did.linked);
        if let Some(asked) = did.asked {
            self.model.ask(asked);
        }
        if let Some(row) = did.finds {
            self.open_wizard(row);
        }
        let foot = ui.vertical(|ui| {
            let around = Around {
                model: &self.model,
                picking: &self.picking,
                selected: &self.selected.0,
                head,
            };
            *is_setpoint_shown = self.ghosts.legend(ui, around);
            let asked = self.extras.legend(ui, &self.model);
            self.under(ui, head);
            asked
        });
        if let Some(asked) = foot.inner {
            self.model.ask(asked);
        }
        let foot = foot.response.rect.height();
        if (foot - self.foot).abs() > 0.5 {
            self.foot = foot;
            ui.ctx().request_repaint();
        }
    }

    /// The standard views, and the buttons of the list, of the row on the timeline and of the export.
    fn head(&mut self, ui: &mut Ui, (is_list_shut, is_row_shown): (&mut bool, &mut bool), head: Option<SessionTime>) {
        ui.horizontal_wrapped(|ui| {
            if ui.add(ActionButton::new("Fit", "Shows the whole robot, from where it is looked at now")).clicked() {
                self.view.fit();
            }
            for (preset, label, about) in VIEWS {
                if Tip::new(label).text(about).show(ui.button(label)).clicked() {
                    self.view.view(preset);
                }
            }
            let list = ui.add(egui::Button::selectable(!*is_list_shut, "Joints"));
            let about = "Shows or folds away the list of the joints and the tracks that move them";
            if Tip::new("Joints").text(about).show(list).clicked() {
                *is_list_shut = !*is_list_shut;
            }
            self.row_button(ui, is_row_shown);
            self.export(ui, head);
        });
    }

    /// The button that has the timelines show the robot in small pictures.
    fn row_button(&self, ui: &mut Ui, is_row_shown: &mut bool) {
        #[cfg(not(target_arch = "wasm32"))]
        let off = crate::row::why_not(&self.exports.1);
        #[cfg(target_arch = "wasm32")]
        let off = Some("The web app draws no small pictures: use the app on a computer");
        let button = ui.add_enabled(off.is_none(), egui::Button::selectable(*is_row_shown && off.is_none(), "Row"));
        let about = "Shows the robot on the timeline as a row of small pictures, one at as many moments as fit, or takes it away";
        if Tip::new("Row on the timeline").text(about).off_because(off).show(button).clicked() {
            *is_row_shown = !*is_row_shown;
        }
    }

    /// Has the timelines of the project in front show the row, if it `is_shown`.
    #[cfg(not(target_arch = "wasm32"))]
    fn follow_row(&mut self, is_shown: bool) {
        let (project, row) = &mut self.row;
        if core::mem::replace(project, self.model.project()) != self.model.project() {
            *row = None;
        }
        crate::row::follow(row, (&self.exports.1, &self.commands), &self.model, is_shown);
    }

    /// The button that exports the robot as it stands at `head`.
    fn export(&mut self, ui: &mut Ui, head: Option<SessionTime>) {
        let about = "Writes a file: a picture of the robot, a video of it over a span, or the data of its joints. Asks which and where to.";
        let off = if cfg!(target_arch = "wasm32") {
            Some("The web app writes no files of views: use the app on a computer")
        } else {
            self.built.is_none().then_some("The robot is not read yet")
        };
        if !ui.add(ActionButton::new("Export…", about).disabled_because(off)).clicked() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let asked = crate::export::Exports {
                commands: &self.commands,
                set: self.model.name(),
                rows: self.model.rows(),
                selected: &self.selected.0,
                head,
                points: self.view.rect().map_or(PICTURE, |rect| rect.size()),
            };
            let (request, view) = asked.asked(ui.ctx());
            self.exports.0.open(request, Box::new(view));
        }
        #[cfg(target_arch = "wasm32")]
        let _unused = head;
    }

    /// The robot in the room of `ui`; the row of the joint whose part is under the pointer.
    fn robot(&mut self, ui: &mut Ui, tokens: &Tokens) -> Option<usize> {
        let size = ui.available_size();
        let Some((posed, built)) = self.model.posed().cloned().zip(self.model.built().cloned()) else {
            ui.allocate_space(size);
            return None;
        };
        self.place(&posed, &built, tokens);
        let seat = self.steer(ui);
        let shown = self.view.show_sized(ui, size);
        #[cfg(not(target_arch = "wasm32"))]
        crate::portrait::tell_camera(ui.ctx(), (self.model.project(), self.model.name()), self.view.camera);
        seat.drawn(ui, shown.response.rect);
        self.take_drop(ui, shown.response.rect);
        let row_of = |pick: Pick| row_of_part(&posed.reading.robot, self.model.rows(), pick.part()?);
        if let Some(row) = shown.clicked.and_then(row_of).and_then(|row| self.model.rows().get(row)) {
            self.picking.pick(ui.ctx(), row);
        }
        if let Some(said) = shown.hovered.and_then(|pick| self.extras.hover(pick.part()?)) {
            shown.response.clone().on_hover_ui_at_pointer(|ui| {
                ui.label(said);
            });
        }
        let row = shown.hovered.and_then(row_of)?;
        ve_basics::hover_link(ui, link(self.model.name(), self.model.rows().get(row)?), &shown.response);
        Some(row)
    }

    /// Takes a number that is dropped on a part of the robot, which was drawn in `room`.
    fn take_drop(&mut self, ui: &Ui, room: Rect) {
        if sw_fields_ui::dragged(ui.ctx()).is_none() {
            return;
        }
        // the view tells no part as hovered while something else is dragged
        let at = ui.ctx().pointer_latest_pos().filter(|at| room.contains(*at));
        let part = at.and_then(|at| {
            let ray = self.view.projector(room).ray(at);
            self.view.picker().ray_parts(self.view.scene(), self.view.parts.as_deref()?, &ray)?.part
        });
        if let Some(asked) = self.extras.aim(ui, (room, part), (&self.model, &self.commands)) {
            self.model.ask(asked);
        }
    }

    /// Puts the parts of the robot where the pose has them, those of the ghosts beside them, and the words at them.
    fn place(&mut self, posed: &Posed, built: &Arc<Built>, tokens: &Tokens) {
        if self.built.as_ref().is_none_or(|own| !Arc::ptr_eq(own, built)) {
            self.view.set_model(&built.model);
            self.built = Some(Arc::clone(built));
        }
        let tints = tints_of(tokens);
        let rows = (self.model.rows(), self.lit);
        let robot = &posed.reading.robot;
        let mut parts: Vec<Part> = built.parts(robot, self.model.moment(), rows, tints);
        self.view.marks = marks(&parts, rows, &self.selected.0, tints);
        self.extras.tint(&mut parts, tints);
        let (arrows, values) = self.extras.drawn(built, &self.model, tokens);
        self.view.marks.extend(values);
        parts.extend(arrows);
        parts.extend(self.wizard_ghost(built, robot, tokens));
        let (ghost, named) = self.ghosts.drawn(built, &self.model, tokens.colors.accent_alt);
        parts.extend(ghost);
        self.view.marks.extend(named);
        if self.view.parts.as_ref() != Some(&parts) {
            self.view.parts = Some(parts);
        }
        // the project's selection, not the last click here, says what is selected
        self.view.selected_parts = self.selected.0.iter().filter_map(|row| self.model.rows().get(*row)?.part).collect();
    }

    /// Turns the view by a 3D mouse; its seat, to be told where the view was drawn.
    fn steer(&mut self, ui: &Ui) -> Seat {
        let seat = Seat::chart(ui.scope_id().with("robot.puck"));
        if let Some(puck) = seat.take(ui.ctx()) {
            self.view.navigate(Nav {
                pan: vec2(puck.pan_px_per_s.x, -puck.pan_px_per_s.y),
                zoom: puck.zoom_per_s,
                rotate: [0.0; 3],
            });
        } else {
            self.view.navigate(Nav::default());
        }
        seat
    }

    /// The parts of the ghost that the wizard shows; none while it is closed or has no pose to show.
    fn wizard_ghost(&self, built: &Built, robot: &Robot, tokens: &Tokens) -> Vec<Part> {
        let shown = self.wizard.as_ref().and_then(|wizard| Some((wizard, wizard.ghost(robot, self.model.moment())?)));
        shown.map_or_else(Vec::new, |(wizard, ghost)| built.ghost(robot, (&ghost, wizard.joint()), tokens.colors.accent))
    }

    /// Opens the wizard on the joint of `row`.
    fn open_wizard(&mut self, row: usize) {
        let Some((posed, row)) = self.model.posed().zip(self.model.rows().get(row)) else {
            return;
        };
        let reads = Reads {
            api: self.model.api().clone(),
            commands: self.commands.clone(),
            set: self.model.name().to_owned(),
            project: self.model.project(),
        };
        self.wizard = Wizard::new(reads, &posed.reading.robot, row);
    }

    /// Lets the wizard take what it read. It closes when another project or no robot shows.
    fn follow_wizard(&mut self, ctx: &egui::Context, head: Option<SessionTime>) {
        let project = self.model.project();
        self.wizard = self.wizard.take().filter(|wizard| wizard.project() == project);
        match (&mut self.wizard, self.model.posed()) {
            (Some(wizard), Some(posed)) => wizard.follow(ctx, posed, head),
            _ => self.wizard = None,
        }
    }

    /// The wizard in the place of the list; what it asks for as it ends.
    fn wizard_ui(&mut self, ui: &mut Ui) -> Option<Ask> {
        let (wizard, posed) = self.wizard.as_mut().zip(self.model.posed())?;
        let area = ScrollArea::vertical().id_salt("robot.wizard").auto_shrink([false, false]);
        let done = area.show(ui, |ui| wizard.ui(ui, posed)).inner?;
        self.wizard = None;
        match done {
            Done::Take(binding) => Some(Ask::Bind(binding)),
            Done::Close => None,
        }
    }

    fn list(&mut self, ui: &mut Ui) -> Did {
        if self.wizard.is_some() {
            return Did { asked: self.wizard_ui(ui), ..Did::default() };
        }
        if self.joints.is_open() || self.extras.is_open() {
            self.model.read_offers();
        }
        // the forms below change the rest of what they are part of
        let heats = self.extras.heats.clone();
        let shown = Shown {
            commands: &self.commands,
            set: self.model.name(),
            rows: self.model.rows(),
            lit: self.lit,
            selected: &self.selected.0,
            offers: self.model.offers(),
            heats: &heats,
        };
        let area = ScrollArea::vertical().id_salt("robot.joints").auto_shrink([false, false]);
        let (joints, extras) = (&mut self.joints, &mut self.extras);
        let done = area.show(ui, |ui| {
            let did = joints.ui(ui, &shown);
            (did, extras.forms(ui, (&self.model, &self.commands)))
        });
        let (did, asked) = done.inner;
        Did { asked: did.asked.or(asked), ..did }
    }

    /// Lights the row `pointed` at here, its part and its lanes; else the one pointed at elsewhere: `linked` by another view of the
    /// set, or by its lane.
    fn point(&mut self, ctx: &egui::Context, pointed: Option<usize>, linked: Option<usize>) {
        let project = self.model.project();
        let rows = self.model.rows();
        let row = pointed.and_then(|row| rows.get(row));
        let lanes: Vec<_> = row.iter().flat_map(|row| &row.lanes).map(|lane| lane.track).collect();
        self.pointer.point_all(ctx, project, &lanes);
        let of_lane = || {
            let lane = sw_timeline_ui::pointed_lane(ctx, project)?;
            rows.iter().position(|row| row.has_lane(lane))
        };
        let lit = pointed.or(linked).or_else(of_lane);
        if lit != self.lit {
            self.lit = lit;
            ctx.request_repaint();
        }
    }

    /// What is said under the robot.
    fn under(&self, ui: &mut Ui, head: Option<SessionTime>) {
        #[cfg(not(target_arch = "wasm32"))]
        let row = crate::row::ShownRow::failed(self.row.1.as_ref());
        #[cfg(target_arch = "wasm32")]
        let row = None;
        for why in self.model.failures().chain(self.selected.1.clone()).chain(row) {
            ve_theme::props::notice(ui, Tone::Crit, why);
        }
        let is_loading = self.model.is_loading(ui.ctx(), head) || self.model.built().is_none();
        ui.horizontal_wrapped(|ui| {
            if is_loading && self.model.failures().next().is_none() {
                let about = "The robot is shown as it was read last, until the pose of the playhead is there";
                let ink = Tone::Warn.ink(&Tokens::of_ui(ui));
                Tip::new("Loading").text(about).show(ui.colored_label(ink, "loading"));
            }
            if head.is_none() {
                ui.muted_label("The playhead is nowhere: click the ruler of the timeline to put it there.");
            }
            told(ui, self.model.foot());
            if let Some(built) = self.model.built() {
                let square = format!("a square is {}", built.square);
                let about =
                    "The size of a square of the ground. The axes at the root of the robot are as long: X red, Y green, Z blue and up.";
                Tip::new("Ground").value(square.as_str()).text(about).show(ui.muted_label(&square));
            }
        });
        if head.is_some() {
            states(ui, self.model.foot());
        }
        self.notes(ui);
    }

    /// What of the robot is not drawn as its files have it.
    fn notes(&self, ui: &mut Ui) {
        let mut notes: Vec<String> = self.model.built().map(|built| built.said.clone()).unwrap_or_default();
        let is_coarse = notes.iter().any(|note| note.contains("drawn coarse"));
        notes.extend(self.model.posed().map(|posed| sw_poses::robot::not_read(&posed.reading)).unwrap_or_default());
        if notes.is_empty() {
            return;
        }
        let coarse = if is_coarse { ", some meshes coarse" } else { "" };
        let header = format!("Not drawn as in its files: {}{coarse}", notes.len());
        let (head, _) = ve_basics::fold_rest(ui, "robot.notes", header, |ui| {
            let area = ScrollArea::vertical().id_salt("robot.notes").max_height(NOTES_HEIGHT);
            area.show(ui, |ui| {
                for note in &notes {
                    ui.muted_label(sw_panels::shown(note));
                }
            });
        });
        Tip::new("Not drawn as in its files")
            .text("What is left out of the robot or simplified. A click lists it.")
            .show(head);
    }
}

/// The room of the robot and that of the list in `room`: beside each other, or one over the other in a narrow tile.
fn split(room: Rect, is_list_shut: bool) -> (Rect, Option<Rect>) {
    if is_list_shut {
        return (room, None);
    }
    let gap = 6.0;
    let (robot, list) = if room.width() >= LIST_WIDTH + ROOM_LEAST {
        let at = room.right() - LIST_WIDTH;
        (room.with_max_x(at - gap), room.with_min_x(at))
    } else {
        let at = room.top() + room.height() * 0.55;
        (room.with_max_y(at - gap), room.with_min_y(at))
    };
    (robot, Some(list))
}

/// How old the values are and how far their clocks may be off.
fn told(ui: &mut Ui, foot: &Foot) {
    if let Some((name, age)) = &foot.oldest {
        let text = format!("{name} {} old", words::span(*age));
        let about = "The oldest value of the pose: each joint holds the last one its track had";
        Tip::new("Oldest value").value(text.as_str()).text(about).show(ui.label(&text));
    }
    if let Some(error) = foot.clock_error {
        let text = format!("clocks within {}", words::error(error));
        let about = "The largest error of the clocks of these values: two joints may be this far apart in time";
        Tip::new("Clock error").value(text.as_str()).text(about).show(ui.label(&text));
    }
    if !foot.unsure.is_empty() {
        let text = format!("clock error not known: {}", foot.unsure.join(", "));
        let about = "Nobody measured how far the clocks of these values are off";
        Tip::new("Clock error not known").text(about).show(ui.muted_label(&text));
    }
}

/// The joints without a value and those beyond their limits, in words.
fn states(ui: &mut Ui, foot: &Foot) {
    let tokens = Tokens::of_ui(ui);
    if let Some(why) = foot.base {
        let text = format!("Nobody knows how the base is turned, so all is grey: {why}");
        ui.label(RichText::new(text).color(Tone::Warn.ink(&tokens)));
    }
    if !foot.beyond.is_empty() {
        let label = ui.label(RichText::new(format!("Beyond limits: {}", foot.beyond.join(", "))).color(Tone::Crit.ink(&tokens)));
        Tip::new("Beyond limits")
            .text("These joints are drawn with their values as they are, not at the limit")
            .show(label);
    }
    if !foot.missing.is_empty() {
        let text = format!("No value, drawn grey: {}", foot.missing.join(", "));
        let about = "Nobody knows where the parts on these joints are. They are drawn as the robot file has them.";
        Tip::new("No value").text(about).show(ui.muted_label(&text));
    }
}

/// The views of the head: each with its label and its tooltip.
const VIEWS: [(ViewPreset, &str, &str); 7] = [
    (ViewPreset::Iso, "Iso", "Looks from the front, the right and above"),
    (ViewPreset::Front, "Front", "Looks along Y, with Z up"),
    (ViewPreset::Back, "Back", "Looks against Y, with Z up"),
    (ViewPreset::Left, "Left", "Looks along X, with Z up"),
    (ViewPreset::Right, "Right", "Looks against X, with Z up"),
    (ViewPreset::Top, "Top", "Looks down, with Y up on the screen"),
    (ViewPreset::Bottom, "Bottom", "Looks up from below"),
];
