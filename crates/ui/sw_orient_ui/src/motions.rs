//! How the sensor sits on its thing, by three motions (TL-386): the person holds the thing level, tilts it forward and turns it left,
//! and says at each that it stands so. The person picks the answer; nothing is kept by itself.

use crate::asking::Asking;
use crate::finding::Now;
use crate::keeping::no_call;
use crate::reading::{Around, Shown};
use egui::Ui;
use sw_api::sw_session_api::{MountingFound, MountingMotions, OrientationMounting, OrientationOwned, Orientations as _, Session as _};
use sw_api_types::SessionTime;
use sw_panels::Api;
use sw_turns::Convention;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The motions in their order: what the button is called, and how the thing is held.
const MOTIONS: [(&str, &str); 3] = [
    ("Held level", "The thing stands level, its nose ahead"),
    ("Tilted forward", "From level, its nose is tilted down by some 45\u{b0}, straight ahead"),
    (
        "Turned left",
        "Level again, and turned to the left by some 90\u{b0}: counterclockwise when seen from above",
    ),
];

/// The times of the three motions, and the mounting they say.
#[derive(Default)]
pub(crate) struct Mounting {
    at: [Option<SessionTime>; 3],
    found: Asking<MountingFound>,
    /// The answer that came is not in view yet.
    is_new: bool,
}

impl Mounting {
    /// Draws the motions and the answers; the orientation with the mounting picked. `off` says why none can be picked.
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        asked: (Around<'_>, Option<&Api>),
        ((now, shown), off): ((Now<'_>, Option<Shown>), Option<&str>),
    ) -> Option<OrientationOwned> {
        self.found.follow(ui.ctx());
        Tip::new("How the sensor sits")
            .text("The fixed turn between the sensor and the thing it is mounted on, with X as the nose of the thing and Z as its top")
            .show(ui.label("How the sensor sits on its thing, by three motions"));
        ui.muted_label("Hold each for a moment and click its button: the time shown counts, live or at the playhead");
        let Some(Ok(convention)) = now else {
            ui.muted_label("first pick what the numbers mean");
            return None;
        };
        let waits = self.found.is_waiting().then_some("The mounting is being worked out");
        let no_time = shown
            .is_none()
            .then_some("No time is shown: put the playhead where the thing was held so, or record");
        let no_motion = no_call(asked).or(waits).or(no_time);
        let clicked = ui.horizontal_wrapped(|ui| self.buttons(ui, no_motion)).inner;
        if let Some((slot, shown)) = clicked.and_then(|nth| self.at.get_mut(nth)).zip(shown) {
            *slot = Some(shown.at);
            self.ask(asked);
        }
        let drawn = ui.scope(|ui| self.answers(ui, convention, off));
        if self.is_new && self.found.answer().is_some() {
            self.is_new = false;
            // in a low window the answer comes below what is in view
            drawn.response.scroll_to_me(None);
        }
        drawn.inner
    }

    /// The button of each motion; which was clicked.
    fn buttons(&self, ui: &mut Ui, off: Option<&str>) -> Option<usize> {
        let mut clicked = None;
        for (nth, ((label, about), at)) in MOTIONS.into_iter().zip(self.at).enumerate() {
            if ui.add(ActionButton::new(label, about).disabled_because(off)).clicked() {
                clicked = Some(nth);
            }
            let (text, tone) = if at.is_some() {
                ("taken", Tone::Good)
            } else {
                ("not yet", Tone::Neutral)
            };
            ui.badge(text, tone, "Whether the time of this motion is taken; another click takes the time shown instead");
        }
        clicked
    }

    /// Asks for the mounting once all three times are taken.
    fn ask(&mut self, (around, api): (Around<'_>, Option<&Api>)) {
        let ([Some(level), Some(forward), Some(left)], Some(api)) = (self.at, api) else {
            return;
        };
        let track = around.track.track;
        let motions = MountingMotions { level, forward, left };
        self.is_new = true;
        self.found
            .ask(sw_panels::run(api, Spec::read("session.orientations.find_mounting"), move |caller| async move {
                Ok(caller.session().orientations().find_mounting(&caller.cx(), track, motions).await?)
            }));
    }

    /// The mountings that the motions say, each as a button; `convention` with the one picked.
    fn answers(&self, ui: &mut Ui, convention: &Convention, off: Option<&str>) -> Option<OrientationOwned> {
        let found = match self.found.answer()? {
            Ok(found) => found,
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Warn, format!("The motions say no mounting: {why}"));
                return None;
            }
        };
        let orientation = match sw_turns::told(convention.orientation()) {
            Ok(orientation) => orientation,
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The mounting cannot be kept: {why}"));
                return None;
            }
        };
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(right_angled) = found.right_angled {
                let about = "Keeps the nearest mounting at right angles, for the lane and this view. An undo takes it back";
                let button = ActionButton::new(format!("Right angles: {}", words(right_angled)), about).primary();
                if ui.add(button.disabled_because(off)).clicked() {
                    picked = Some(right_angled);
                }
            }
            let about =
                "Keeps the mounting as it was measured, with the error of the hand, for the lane and this view. An undo takes it back";
            let button = ActionButton::new(format!("As measured: {}", words(found.measured)), about);
            if ui.add(button.disabled_because(off)).clicked() {
                picked = Some(found.measured);
            }
        });
        let text = format!(
            "{:.0}\u{b0} from right angles, the motions {:.0}\u{b0} astray",
            found.apart.get(),
            found.astray.get()
        );
        Tip::new("How sure it is")
            .text("How far the measured mounting is from the nearest at right angles, and how far the motions went about another axis than asked for")
            .show(ui.muted_label(text));
        picked.map(|mounting| OrientationOwned { mounting: Some(mounting), ..orientation })
    }
}

/// A mounting in words.
fn words(mounting: OrientationMounting) -> String {
    // no minus before a zero
    let [roll, pitch, yaw] = [mounting.roll, mounting.pitch, mounting.yaw].map(|angle| angle.get().round() + 0.0);
    format!("roll {roll:.0}\u{b0}, pitch {pitch:.0}\u{b0}, yaw {yaw:.0}\u{b0}")
}
