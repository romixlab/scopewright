//! "Find from the data": the conventions that the numbers may follow, ranked by what the accelerometer and the gyroscope measured, each
//! with its error (TL-386). The person picks one; nothing is kept by itself.

use crate::asking::Asking;
use crate::keeping::{Keeping, no_call};
use crate::motions::Mounting;
use crate::reading::{Around, Shown};
use egui::{ScrollArea, Ui};
use sw_api::sw_session_api::{
    MountingAngle, OrientationFitOwned, OrientationOwned, OrientationSearch, Orientations as _, OrientationsFoundOwned, Session as _,
};
use sw_linked_ui::names::lane_name;
use sw_panels::Api;
use sw_turns::{Convention, NoConvention};
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// How many answers are shown before the fold.
const SHOWN: usize = 4;
/// The share of the view's height that the answers take at most; the model has the rest.
const SHARE_MAX: f32 = 0.5;

/// What the numbers mean now.
pub(crate) type Now<'a> = Option<&'a Result<Convention, NoConvention>>;

/// The search, its answers and the three motions.
#[derive(Default)]
pub(crate) struct Finding {
    is_open: bool,
    found: Asking<OrientationsFoundOwned>,
    keeping: Keeping,
    mounting: Mounting,
}

impl Finding {
    /// The button in the head that opens the search, or closes it.
    pub(crate) fn button(&mut self, ui: &mut Ui, asked: (Around<'_>, Option<&Api>)) {
        let (around, _) = asked;
        if sw_timeline_ui::wants_find(ui.ctx(), around.project, around.track.track) {
            self.is_open = true;
            self.look(asked);
        }
        let button = ui.selectable_label(self.is_open, "Find from the data\u{2026}");
        let button = Tip::new("Find from the data")
            .text(
                "Compares each meaning the numbers may have with the accelerometer and the gyroscope of the same device, and shows how \
                 far off each is. Nothing changes until you pick one",
            )
            .show(button);
        if button.clicked() {
            self.is_open = !self.is_open;
            if self.is_open && self.found.answer().is_none() {
                self.look(asked);
            }
        }
    }

    /// Asks for the answers, where that can be asked now.
    fn look(&mut self, asked: (Around<'_>, Option<&Api>)) {
        let (around, Some(api)) = asked else { return };
        if self.found.is_waiting() || no_call(asked).is_some() {
            return;
        }
        let track = around.track.track;
        let everywhere = OrientationSearch { range: None, accelerometer: None, gyroscope: None };
        self.found
            .ask(sw_panels::run(api, Spec::read("session.orientations.find"), move |caller| async move {
                Ok(caller.session().orientations().find(&caller.cx(), track, everywhere).await?)
            }));
    }

    /// Draws the answers below the head while the search is open. `now` is what the numbers mean, `shown` the time shown.
    pub(crate) fn ui(&mut self, ui: &mut Ui, asked: (Around<'_>, Option<&Api>), (now, shown): (Now<'_>, Option<Shown>)) {
        if self.keeping.take_answer(ui.ctx()) {
            // it was measured by what the numbers meant before
            self.mounting = Mounting::default();
        }
        self.found.follow(ui.ctx());
        self.keeping.problems(ui);
        if !self.is_open {
            return;
        }
        let height = ui.available_height() * SHARE_MAX;
        let picked = ScrollArea::vertical().id_salt("orientation.finding").max_height(height).show(ui, |ui| {
            let off = self.keeping.off(asked, now);
            let convention = self.answers(ui, asked, off.as_deref());
            ui.separator();
            convention.or(self.mounting.ui(ui, asked, ((now, shown), off.as_deref())))
        });
        if let Some((api, picked)) = asked.1.zip(picked.inner) {
            self.keeping.send(api, asked.0.track.track, picked);
        }
    }

    /// The answers and what they came from; the one picked.
    fn answers(&mut self, ui: &mut Ui, asked: (Around<'_>, Option<&Api>), off: Option<&str>) -> Option<OrientationOwned> {
        let waits = self.found.is_waiting().then_some("It is looking at the data now");
        let again = ActionButton::new("Look again", "Compares the conventions with all that is recorded now");
        if ui.add(again.disabled_because(no_call(asked).or(waits))).clicked() {
            self.look(asked);
        }
        let found = match self.found.answer() {
            Some(Ok(found)) => found,
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("Nothing was compared: {why}"));
                return None;
            }
            None => {
                ui.muted_label(waits.unwrap_or("nothing compared yet"));
                return None;
            }
        };
        verdict(ui, found);
        compared(ui, asked.0, found);
        fits(ui, found, off)
    }
}

/// Whether the first answer is sure, and what would decide it.
fn verdict(ui: &mut Ui, found: &OrientationsFoundOwned) {
    if found.doubt.is_some() {
        ve_theme::props::notice(ui, Tone::Warn, format!("Cannot decide. {}", found.words.as_str()));
    } else {
        ve_theme::props::notice(ui, Tone::Good, "The first fits what was measured, and no other does. Pick it to keep it");
    }
}

/// What the conventions were compared with.
fn compared(ui: &mut Ui, around: Around<'_>, found: &OrientationsFoundOwned) {
    let name = |track: Option<sw_api_types::TrackId>| track.map_or_else(|| "none".to_owned(), |track| lane_name(around.captures, track));
    let text = format!(
        "accelerometer: {}, {} moments at rest, tilted by up to {:.0}\u{b0}; gyroscope: {}, {} turning moments",
        name(found.accelerometer),
        found.at_rest.get(),
        found.tilt.get(),
        name(found.gyroscope),
        found.turning.get()
    );
    Tip::new("Compared with")
        .text("The sensors of the same device on the same clock. At rest the accelerometer tells which way is up; the gyroscope tells the axis of a turn")
        .show(ui.muted_label(text));
}

/// The rows of the answers, those after the first few under a fold; the one picked.
fn fits(ui: &mut Ui, found: &OrientationsFoundOwned, off: Option<&str>) -> Option<OrientationOwned> {
    let is_sure = found.doubt.is_none();
    let (first, rest) = found.fits.split_at(SHOWN.min(found.fits.len()));
    let mut picked = None;
    for (nth, fit) in first.iter().enumerate() {
        picked = picked.or(row(ui, fit, (is_sure && nth == 0, off)));
    }
    if !rest.is_empty() {
        let (header, below) = ve_basics::fold_rest(ui, "orientation.finding.rest", format!("{} that fit worse", rest.len()), |ui| {
            let picked = rest
                .iter()
                .fold(None, |picked: Option<OrientationOwned>, fit| picked.or(row(ui, fit, (false, off))));
            if found.left_out.get() > 0 {
                ui.muted_label(format!("the other {} conventions are farther off than all of these", found.left_out.get()));
            }
            picked
        });
        Tip::new("Worse answers").text("A click shows them, each with its error").show(header);
        picked = picked.or(below.flatten());
    }
    picked
}

/// One answer as a button and its error; the answer where the button is clicked.
fn row(ui: &mut Ui, fit: &OrientationFitOwned, (is_best, off): (bool, Option<&str>)) -> Option<OrientationOwned> {
    let row = ui.horizontal_wrapped(|ui| {
        let button = ActionButton::new(
            fit.words.as_str(),
            "Keeps this as what the numbers mean, for the lane and this view. An undo takes it back",
        );
        let button = if is_best { button.primary() } else { button };
        let is_picked = ui.add(button.disabled_because(off)).clicked();
        Tip::new("Error")
            .text("How far this convention is from what was measured: the larger of the error of its up and that of its turns")
            .show(ui.label(format!("{:.1}\u{b0} off", fit.error.get())));
        let part = |name: &str, error: Option<MountingAngle>| {
            error.map_or_else(|| format!("{name} not compared"), |error| format!("{name} {:.1}\u{b0}", error.get()))
        };
        let text = format!("{}, {}", part("up", fit.up_error), part("turns", fit.turn_error));
        Tip::new("Both errors")
            .text("Up against the accelerometer, and the axis of each turn against the gyroscope, as root mean squares")
            .show(ui.muted_label(text));
        is_picked
    });
    row.inner.then(|| fit.orientation.clone())
}
