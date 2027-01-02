//! The dialog of Operators ▸ Scale and offset (TL-283): the two numbers a lane's values are multiplied by and moved by, asked
//! for before the track is made.

use egui::{Button, Context, DragValue, Id, Ui};
use sw_api::sw_analyses_api::Operator;
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_linked_ui::names::lane_name_in;
use ve_theme::Tip;

/// The width of the dialog, in points.
const WIDTH: f32 = 320.0;
/// How far a drag of one point moves a number.
const DRAG_STEP: f64 = 0.01;

/// What became of the dialog in a frame.
pub(crate) enum Went {
    On,
    Closed,
    Asked(Operator),
}

/// The dialog while it is open.
pub(crate) struct Dialog {
    /// The lane it was opened on, where a failure is said.
    pub(crate) lane: LaneTrack,
    /// The series the track is made of.
    pub(crate) input: TrackRef,
    /// What the lane is called.
    name: String,
    factor: f64,
    offset: f64,
}

impl Dialog {
    /// The dialog of `lane` of `store`; `None` where that is no series.
    pub(crate) fn of(lane: LaneTrack, store: &Store) -> Option<Self> {
        Some(Self {
            lane,
            input: sw_jobs::operator::series_of(store, lane.track)?,
            name: lane_name_in(store, lane.track),
            factor: 1.0,
            offset: 0.0,
        })
    }

    /// Draws it.
    pub(crate) fn show(&mut self, ctx: &Context) -> Went {
        let mut is_open = true;
        let title = format!("Scale and offset of {}", self.name);
        let window = egui::Window::new(title).id(Id::unique("sw_timeline_ui.scale")).open(&mut is_open);
        let shown = window.collapsible(false).resizable(false).default_width(WIDTH).show(ctx, |ui| {
            ui.set_width(WIDTH);
            self.contents(ui)
        });
        match shown.and_then(|shown| shown.inner) {
            _ if !is_open => Went::Closed,
            Some(went) => went,
            None => Went::On,
        }
    }

    fn contents(&mut self, ui: &mut Ui) -> Went {
        let about = "Each value of the lane is multiplied by it. 0.001 makes thousandths, -1 turns the sign.";
        number(ui, ("Factor", about), &mut self.factor);
        let about = "Added to each value after the factor, in the lane's own unit.";
        number(ui, ("Offset", about), &mut self.offset);
        ui.separator();
        ui.horizontal(|ui| {
            let changes_nothing = self.factor == 1.0 && self.offset == 0.0;
            let make = ui.add_enabled(!changes_nothing, Button::new("Make the track"));
            let off = changes_nothing.then_some("Factor 1 and offset 0 change nothing. Set one of them.");
            let about = "Makes a track of the lane's values times the factor, and the offset more. The lane stays as it is.";
            if Tip::new("Make the track").text(about).off_because(off).show(make).clicked() {
                return Went::Asked(Operator::Scale { factor: self.factor, offset: self.offset });
            }
            let cancel = Tip::new("Cancel").text("Closes this and makes no track.").show(ui.button("Cancel"));
            if cancel.clicked() { Went::Closed } else { Went::On }
        })
        .inner
    }
}

/// A number with its name before it.
fn number(ui: &mut Ui, (name, about): (&str, &str), value: &mut f64) {
    ui.horizontal(|ui| {
        let label = ui.label(name);
        let field = ui.add(DragValue::new(value).speed(DRAG_STEP).range(f64::MIN..=f64::MAX));
        Tip::new(name).text(about).show(field.labelled_by(label.id));
    });
}
