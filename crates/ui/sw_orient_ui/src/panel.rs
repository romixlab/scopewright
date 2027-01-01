//! A frame of the view: the head with the views and the model, what the track says in words, and the model.

use crate::body::Body;
use crate::choice::Choice;
use crate::finding::Finding;
use crate::reading::{Around, Reading, Shown, old, why};
use egui::{Ui, vec2};
use sw_data::track_settings::model_of;
use sw_linked_ui::ages::span;
use sw_models_ui::{Shape, of_file};
use sw_panels::puck::Seat;
use sw_panels::{Api, Home};
use sw_timeline_ui::LanePointer;
use sw_turns::{Convention, NoConvention, Stands, TurnAt};
use ve_spacemouse::Nav;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ve_view3d::glam::Quat;
use ve_view3d::{Camera, View3d, ViewPreset};

/// The least height of the model, in points.
const HEIGHT_LEAST: f32 = 60.0;

/// The directions the head offers.
const VIEWS: [(ViewPreset, &str, &str); 7] = [
    (ViewPreset::Iso, "Iso", "Looks from the front, the right and above"),
    (ViewPreset::Front, "Front", "Looks along Y of the world, with Z up"),
    (ViewPreset::Back, "Back", "Looks against Y of the world, with Z up"),
    (ViewPreset::Left, "Left", "Looks along X of the world, with Z up"),
    (ViewPreset::Right, "Right", "Looks against X of the world, with Z up"),
    (ViewPreset::Top, "Top", "Looks down, with Y up on the screen"),
    (ViewPreset::Bottom, "Bottom", "Looks up from below"),
];

/// The view on one track.
pub(crate) struct Panel {
    view: View3d,
    /// Whether the camera looks at the model already; else it is fitted to the first one drawn.
    is_framed: bool,
    body: Option<Body>,
    reading: Reading,
    choice: Choice,
    finding: Finding,
    pointer: LanePointer,
    /// How the model was turned in the last frame.
    turned: Option<Quat>,
}

impl Panel {
    /// A view in the window `home` that looks as `camera`, or fits the model for none.
    pub(crate) fn new(home: &Home, camera: Option<Camera>) -> Self {
        let mut view = home.render_state().as_ref().map_or_else(View3d::without_gpu, View3d::new);
        if let Some(camera) = camera {
            view.camera = camera;
        }
        Self {
            view,
            is_framed: camera.is_some(),
            body: None,
            reading: Reading::default(),
            choice: Choice::default(),
            finding: Finding::default(),
            pointer: LanePointer::default(),
            turned: None,
        }
    }

    /// Goes on in the window `home`.
    pub(crate) fn moved(&mut self, home: &Home) {
        self.view.moved(home.render_state().as_ref());
    }

    /// Where the model is looked at from; `None` before it was drawn.
    pub(crate) fn camera(&self) -> Option<Camera> {
        self.is_framed.then_some(self.view.camera)
    }

    /// How the model was turned in the last frame; `None` while it was not drawn.
    pub(crate) const fn turned(&self) -> Option<Quat> {
        self.turned
    }

    /// Draws a frame.
    pub(crate) fn ui(&mut self, ui: &mut Ui, (around, api): (Around<'_>, Option<&Api>)) {
        let shown = self.reading.follow(ui.ctx(), around);
        let own = model_of(around.captures.store(), around.track.track);
        let shape = own.as_deref().map(|path| of_file(ui.ctx(), around.commands, (around.project, path)));
        ui.horizontal_wrapped(|ui| {
            self.head(ui);
            self.choice.ui(ui, (around, api), own.as_deref());
            self.finding.button(ui, (around, api));
        });
        self.choice.problems(ui, shape.as_ref());
        self.words(ui, shown);
        self.finding.ui(ui, (around, api), (self.reading.convention(), shown));
        if !matches!(self.reading.convention(), Some(Ok(_))) {
            self.turned = None;
            self.pointer.point(ui.ctx(), around.project, None);
            return;
        }
        let is_over = self.model(ui, shape.as_ref());
        self.pointer.point(ui.ctx(), around.project, is_over.then_some(around.track.track));
    }

    /// The buttons of the camera.
    fn head(&mut self, ui: &mut Ui) {
        if ui.add(ActionButton::new("Fit", "Shows the whole model, from where it is looked at now")).clicked() {
            self.is_framed = false;
        }
        for (preset, label, about) in VIEWS {
            if Tip::new(label).text(about).show(ui.button(label)).clicked() {
                self.view.camera.rotation = preset.rotation();
                self.is_framed = false;
            }
        }
    }

    /// What the numbers mean, the numbers, and how old they are.
    fn words(&self, ui: &mut Ui, shown: Option<Shown>) {
        let convention = match self.reading.convention() {
            Some(Ok(convention)) => convention,
            Some(Err(why)) => {
                let tone = if matches!(why, NoConvention::NotSaid) {
                    Tone::Warn
                } else {
                    Tone::Crit
                };
                ve_theme::props::notice(ui, tone, format!("No model is shown: {why}"));
                return;
            }
            None => {
                ve_theme::props::notice(ui, Tone::Crit, "No model is shown: the project is closed");
                return;
            }
        };
        let by = if convention.is_kept() {
            "It is kept with the project"
        } else {
            "The names of the numbers say it"
        };
        Tip::new("Convention")
            .text(format!("How the numbers of the track are read. {by}; the Orientation menu of the lane changes it"))
            .show(ui.label(convention.words()));
        let Some(shown) = shown else {
            ui.muted_label("no time: point at the lane, or click on the timeline to put the playhead");
            return;
        };
        match self.reading.turn() {
            Some(Ok(TurnAt::Held(stands))) => {
                numbers(ui, convention, &stands.numbers);
                state(ui, shown, stands);
            }
            Some(Ok(TurnAt::NoTurn { fault, numbers: said })) => {
                numbers(ui, convention, said);
                ui.badge(fault.to_string(), Tone::Warn, format!("The numbers {} say no orientation", shown.by.words()));
            }
            Some(Ok(TurnAt::Missing(missing))) => {
                ui.badge(why(*missing), Tone::Warn, format!("The track has no value {}", shown.by.words()));
            }
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The track does not read: {why}"));
            }
            None => {}
        }
    }

    /// The model in the rest of `ui`; whether the pointer is over it.
    fn model(&mut self, ui: &mut Ui, shape: Option<&Shape>) -> bool {
        let tokens = Tokens::of_ui(ui);
        let (body, is_new) = Body::of(self.body.take(), shape.and_then(Shape::ready), tokens.colors.line_strong);
        if is_new {
            self.view.set_model(body.model());
        }
        self.turned = match self.reading.turn() {
            Some(Ok(TurnAt::Held(stands))) => Some(quat(stands)),
            _ => None,
        };
        let parts = body.parts(self.turned);
        if self.view.parts.as_ref() != Some(&parts) {
            self.view.parts = Some(parts);
        }
        self.body = Some(body);
        if self.turned.is_some() && !self.is_framed {
            self.view.fit();
            self.is_framed = true;
        }
        let seat = self.steer(ui);
        let size = vec2(ui.available_width(), ui.available_height().max(HEIGHT_LEAST));
        let response = self.view.show_sized(ui, size).response;
        // the model stands for one track: a click on it picks nothing
        self.view.selected_parts.clear();
        seat.drawn(ui, response.rect);
        response.contains_pointer()
    }

    /// Turns the view by a 3D mouse; its seat, to be told where the view was drawn.
    fn steer(&mut self, ui: &Ui) -> Seat {
        let seat = Seat::chart(ui.scope_id().with("orientation.puck"));
        let nav = seat.take(ui.ctx()).map_or_else(Nav::default, |puck| Nav {
            pan: vec2(puck.pan_px_per_s.x, -puck.pan_px_per_s.y),
            zoom: puck.zoom_per_s,
            rotate: [0.0; 3],
        });
        self.view.navigate(nav);
        seat
    }
}

/// The turn of what `stands`, for the 3D view.
#[expect(clippy::cast_possible_truncation, reason = "a turn to be drawn")]
fn quat(stands: &Stands) -> Quat {
    let turn = stands.pose.turn;
    Quat::from_xyzw(turn.x as f32, turn.y as f32, turn.z as f32, turn.w as f32)
}

/// The numbers of the track, each with its name.
fn numbers(ui: &mut Ui, convention: &Convention, said: &[f64]) {
    ui.horizontal_wrapped(|ui| {
        for (name, number) in convention.names().into_iter().zip(said) {
            let text = if number.is_finite() {
                format!("{name} {number:.4}")
            } else {
                format!("{name} no number")
            };
            let label = ui.monospace(text);
            Tip::new(name).text("The number as the track has it, before anything is done to it").show(label);
        }
    });
}

/// Which time is shown, how old the value is there, and what is wrong with it.
fn state(ui: &mut Ui, shown: Shown, stands: &Stands) {
    ui.horizontal_wrapped(|ui| {
        let text = format!("{}, {}", shown.by.words(), old(shown.age(stands)));
        Tip::new("Age of the value")
            .text("Which time is shown, and how long before it the track said these numbers")
            .show(ui.muted_label(text));
        if let Some(late) = shown.late_by(stands) {
            ui.badge("late", Tone::Warn, format!("The next value was due {} before the time shown", span(late)));
        }
        if let Some(off) = stands.pose.off {
            ui.badge(off.to_string(), Tone::Warn, "The numbers are no exact rotation: the nearest one is drawn");
        }
    });
}
