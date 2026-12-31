//! The bottom bar's entry while a camera is open: its name and the button that closes it.

use egui::{Context, Label, RichText, Ui};
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_camera_api::CameraState;
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Millis;

/// The id of the bottom bar's entry.
pub const OPEN_CAMERAS: &str = "open-cameras";

/// How often the bar looks whether a camera opened or closed: an agent's preview changes nothing else of the window.
const LOOK_EVERY: Millis<u32> = Millis::new(500);
/// The room of one camera in the bar, in points.
const WIDTH: f32 = 220.0;
/// Of it, the button and the gaps, in points.
const BUTTON: f32 = 44.0;

/// The open cameras of the process, as each window's bottom bar shows them on every page.
pub struct OpenCameras {
    api: Api,
    commands: Commands,
    open: Vec<(SourceRefOwned, String, CameraState)>,
    closing: Option<Promise<(), Failed>>,
    /// Why the last one did not close.
    failed: Option<String>,
}

impl OpenCameras {
    /// The open cameras of `commands`, closed through `api`.
    pub fn new(api: Api, commands: Commands) -> Self {
        Self { api, commands, open: Vec::new(), closing: None, failed: None }
    }

    /// Looks which cameras are open; the width the entry takes in points, `None` while none is open. Call it once a frame.
    pub fn poll(&mut self, ctx: &Context) -> Option<f32> {
        self.open = self.commands.open_cameras();
        if self.closing.as_ref().is_some_and(|closing| !closing.is_waiting()) {
            let answer = self.closing.take().and_then(|mut closing| closing.take());
            self.failed = answer.and_then(Result::err).map(|why| why.to_string());
        }
        if self.open.is_empty() {
            self.failed = None;
            return None;
        }
        ctx.request_repaint_after(LOOK_EVERY.into());
        // as many as the process opens at once
        Some(WIDTH * self.open.len() as f32)
    }

    /// Draws each open camera with the button that closes it.
    pub fn ui(&mut self, ui: &mut Ui) {
        let mut close = None;
        ui.horizontal(|ui| {
            for (source, name, state) in &self.open {
                let is_clicked = self.camera(ui, name, *state);
                if is_clicked {
                    close = Some(source.clone());
                }
            }
        });
        if let Some(source) = close {
            let make = move |api: sw_api::Caller| {
                let source = source.clone();
                async move { Ok(api.camera().close(&api.cx(), source).await?) }
            };
            self.closing = Some(sw_panels::run(&self.api, Spec::command("camera.close"), make));
        }
    }

    /// Draws the camera called `name`, which stands as `state`; whether it is to close.
    fn camera(&self, ui: &mut Ui, name: &str, state: CameraState) -> bool {
        let (word, tone) = match state {
            CameraState::Recording => ("records", Tone::Crit),
            CameraState::Waiting => ("waits", Tone::Warn),
            _ => ("is open", Tone::Warn),
        };
        let tip = "Closes the camera: its preview and its recording end. The other sources go on.";
        let why = self.closing.is_some().then_some("A camera is closing");
        let close = ActionButton::icon(ph::X, format!("Close {name}"), tip).disabled_because(why);
        // the button first, so a long name is cut and the button is not
        let is_clicked = ui.add(close).clicked();
        let (text, about) = match &self.failed {
            Some(failed) => (format!("{name} did not close"), failed.as_str()),
            None => (format!("{name} {word}"), "This camera is on. It closes once nobody previews or records it."),
        };
        let text = RichText::new(format!("{} {text}", ph::VIDEO_CAMERA)).color(tone.ink(&ui.tokens()));
        let shown = ui.add_sized([WIDTH - BUTTON, ui.available_height()], Label::new(text).truncate());
        Tip::new(name).text(about).show(shown);
        is_clicked
    }
}
