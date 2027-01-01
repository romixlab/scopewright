//! An orientation that the person picked, on its way to the project (TL-386). It is the only thing of the search that changes the track.

use crate::reading::Around;
use egui::Ui;
use sw_api::sw_session_api::{OrientationOwned, Orientations as _, Session as _};
use sw_api_types::TrackId;
use sw_panels::{Api, Failed};
use sw_turns::{Convention, NoConvention};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::Tone;

/// The change on its way, and why the last one was not taken.
#[derive(Default)]
pub(crate) struct Keeping {
    sent: Option<Promise<(), Failed>>,
    refused: Option<String>,
}

/// Why this view asks the session nothing now; `None` where it may.
pub(crate) fn no_call((around, api): (Around<'_>, Option<&Api>)) -> Option<&'static str> {
    if api.is_none() {
        Some("No session: the app gave this view no command API")
    } else if around.commands.focused() != around.project {
        Some("The project of this view is not the one in front: bring that to the front first")
    } else {
        None
    }
}

impl Keeping {
    /// Why no answer can be picked now; `None` where one can. `convention` is what the numbers mean now.
    pub(crate) fn off(&self, asked: (Around<'_>, Option<&Api>), convention: Option<&Result<Convention, NoConvention>>) -> Option<String> {
        if let Some(why) = no_call(asked) {
            return Some(why.to_owned());
        }
        if self.sent.is_some() {
            return Some("The last pick is still being written".to_owned());
        }
        let others = convention?.as_ref().ok()?.others().get();
        (others > 0).then(|| {
            format!("The track keeps several orientations, and a pick would take the other {others} away: change them in the Orientation menu of its lane")
        })
    }

    /// Has the project keep `picked` as the orientation of `track`.
    pub(crate) fn send(&mut self, api: &Api, track: TrackId, picked: OrientationOwned) {
        self.refused = None;
        self.sent = Some(sw_panels::run(api, Spec::command("session.orientations.set"), move |caller| {
            let picked = picked.clone();
            async move { Ok(caller.session().orientations().set(&caller.cx(), track, picked).await?) }
        }));
    }

    /// Takes the answer to the last pick; whether the project keeps it now.
    pub(crate) fn take_answer(&mut self, ctx: &egui::Context) -> bool {
        let Some(sent) = &mut self.sent else { return false };
        if sent.is_waiting() {
            ctx.request_repaint();
            return false;
        }
        let answer = sent.take();
        self.sent = None;
        let is_kept = matches!(answer, Some(Ok(())));
        self.refused = answer.and_then(Result::err).map(|why| why.to_string());
        is_kept
    }

    /// Says why the last pick was not taken.
    pub(crate) fn problems(&self, ui: &mut Ui) {
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, format!("The orientation was not changed: {why}"));
        }
    }
}
