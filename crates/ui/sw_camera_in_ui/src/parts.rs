//! The cameras' part of the Record panel: how each stands, its preview and what is wrong with it.

use crate::picture::Preview;
use crate::set_up::{Chosen, Typed};
use crate::{set_up, words};
use egui::{Context, RichText, Ui};
use std::collections::BTreeMap;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_camera_api::{CameraCodec, CameraInputOwned, CameraInputsOwned, CameraSetUp, CameraState, is_camera};
use sw_api::sw_session_api::{ChangeKind, SourceInfoOwned, WhenBack};
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed};
use sw_record_ui::{Ask, Input, InputParts, LevelControl, PicturePlace, Trouble, preview_chip};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Millis;

/// How often the cameras are read while none is open: another program may take one, or let it go.
const REREAD: Millis<u32> = Millis::new(2_000);
/// How often while one is open: its rate and its losses change by themselves.
const LIVE: Millis<u32> = Millis::new(500);
/// How soon a read that failed is tried again.
const RETRY: Millis<u32> = REREAD;

/// Why the set-up of an open camera does not change.
const IS_OPEN: &str = "The camera is open: close it first. A change counts from the next opening";
/// Why Preview waits.
const BUSY: &str = "The camera was asked for something already";
/// Why the preview of a camera that sends H.264 has no picture.
const NO_PICTURE: &str = "This camera sends H.264, which the preview does not show yet. It records all the same.";

/// What a call came to.
enum Done {
    Read(CameraInputsOwned),
    /// A command of the camera under this role, and why it failed.
    Did(String, Result<(), String>),
}

/// A command of a camera.
#[derive(Clone, Copy)]
enum Act {
    Preview,
    EndPreview,
    Offers,
    SetUp(CameraSetUp),
}

/// What the part keeps of a camera beside what was read.
#[derive(Default)]
struct Kept {
    preview: Preview,
    typed: Typed,
    /// Why its last command failed.
    failed: Option<String>,
    /// A command of it is on its way.
    is_busy: bool,
}

/// The cameras' part of the Record panel. The product crate hands it to the panel.
pub struct CameraParts {
    /// The command API behind its gate.
    api: Api,
    /// The pictures of the previews, which no command carries.
    commands: Commands,
    feed: Feed<Done, Failed, Changes>,
    cameras: Vec<CameraInputOwned>,
    kept: BTreeMap<String, Kept>,
    /// Why no camera can be used here, such as on a system that Scopewright opens none of.
    off: Option<String>,
    /// Why the cameras could not be read.
    unread: Option<String>,
}

/// Whether `what` may change how a camera stands.
fn follows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Sources | ChangeKind::Capture)
}

impl CameraParts {
    /// The part of every camera over `api`, their pictures from `commands`.
    pub fn new(api: Api, commands: Commands) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), follows),
            api,
            commands,
            cameras: Vec::new(),
            kept: BTreeMap::new(),
            off: None,
            unread: None,
        }
    }

    /// The camera of `source`, once it was read.
    fn camera(&self, source: &SourceRefOwned) -> Option<&CameraInputOwned> {
        self.cameras.iter().find(|camera| camera.source == *source)
    }

    /// Sends `act` for the camera of `source`.
    fn send(&mut self, source: &SourceRefOwned, act: Act) {
        let role = source.role.0.as_str().to_owned();
        let (api, of) = (&self.api, source.clone());
        let make = || {
            let of = of.clone();
            sw_panels::run(api, Spec::command("camera.act"), move |api| acted(api, of.clone(), act))
        };
        let is_sent = self.feed.send(make).is_ok();
        let kept = self.kept.entry(role).or_default();
        kept.is_busy = is_sent;
        kept.failed = (!is_sent).then(|| "Too many commands wait: try again".to_owned());
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Read(read) => {
                self.unread = None;
                self.off = read.off.map(|why| why.as_str().to_owned());
                self.cameras = read.cameras.into_inner();
            }
            Done::Did(role, answer) => {
                let kept = self.kept.entry(role).or_default();
                kept.is_busy = false;
                kept.failed = answer.err();
            }
        }
    }

    /// Preview, the size an hour and the format of the camera of `source`.
    fn line(&mut self, ui: &mut Ui, source: &SourceRefOwned) {
        let Some(camera) = self.camera(source).cloned() else { return };
        ui.horizontal_wrapped(|ui| {
            let (glyph, word, meaning, tone) = words::state(camera.state);
            let ink = tone.ink(&ui.tokens());
            let label = ui.label(RichText::new(format!("{glyph} {word}")).color(ink));
            Tip::new(word).text(meaning).show(label);
            if let Some(format) = &camera.format {
                Tip::new("Size and rate")
                    .text("The size of the picture in pixels and the frames a second. Set up changes them.")
                    .show(ui.muted_label(words::format(format)));
            }
            hour(ui, &camera);
            let is_busy = self.kept.get(source.role.0.as_str()).is_some_and(|kept| kept.is_busy);
            let mut on = camera.previews;
            let why = if is_busy {
                Some(BUSY.to_owned())
            } else {
                words::why_not(&camera).filter(|_| !on)
            };
            let tip = if on {
                "Closes the preview. A recording is not affected."
            } else {
                "Opens the camera and shows what it sees. Nothing is saved. The bottom bar names the camera while it is open."
            };
            preview_chip(ui, (&mut on, camera.name.as_str()), (tip, why));
            if on != camera.previews {
                self.send(source, if on { Act::Preview } else { Act::EndPreview });
            }
        });
    }

    /// What is wrong with the camera of `source`; what the person asked of the session.
    fn wrong(&mut self, ui: &mut Ui, source: &SourceRefOwned) -> Option<Ask> {
        if let Some(why) = &self.unread {
            notice(ui, Tone::Crit, format!("The cameras could not be read: {why}"));
        }
        if let Some(kept) = self.kept.get_mut(source.role.0.as_str())
            && let Some(why) = &kept.failed
        {
            notice(ui, Tone::Crit, why.as_str());
            if ui.add(ActionButton::new("Dismiss", "Puts this line away")).clicked() {
                kept.failed = None;
            }
        }
        let camera = self.camera(source)?;
        if let Some(why) = &camera.why {
            notice(ui, Tone::Warn, why.as_str());
        }
        for line in [words::dark(camera), words::lost(camera)].into_iter().flatten() {
            notice(ui, Tone::Warn, line);
        }
        if camera.state != CameraState::Waiting {
            return None;
        }
        let stop = ActionButton::new("Stop waiting", "Does not record again by itself when the camera returns");
        ui.add(stop).clicked().then(|| Ask::WhenBack(source.clone(), WhenBack::Wait))
    }
}

/// What the camera takes on the disk in an hour, beside its buttons.
fn hour(ui: &mut Ui, camera: &CameraInputOwned) {
    let (text, about) = match camera.second {
        Some(second) => (words::hour(second), "Measured as it was open last. A picture with more in it takes more."),
        None => (
            "size not measured".to_owned(),
            "What an hour takes is known once the camera was open for a second: Preview measures it.",
        ),
    };
    Tip::new("Size an hour").text(about).show(ui.muted_label(text));
}

/// Does `act` with the camera of `source`.
async fn acted(api: Caller, source: SourceRefOwned, act: Act) -> Result<Done, Failed> {
    let (cx, role) = (api.cx(), source.role.0.as_str().to_owned());
    let camera = api.camera();
    let answer = match act {
        Act::Preview => camera.preview(&cx, source).await.map(drop),
        Act::EndPreview => camera.end_preview(&cx, source).await,
        Act::Offers => camera.ask_offers(&cx, source).await.map(drop),
        Act::SetUp(set_up) => camera.set_up(&cx, source, set_up).await,
    };
    Ok(Done::Did(role, answer.map_err(|error| error.to_string())))
}

impl InputParts for CameraParts {
    fn claims(&self, source: &SourceInfoOwned) -> bool {
        is_camera(source.source.role.0.as_str(), source.source.path.as_str())
    }

    fn poll(&mut self, ctx: &Context, inputs: &[&SourceInfoOwned]) {
        let api = &self.api;
        let read = || {
            sw_panels::run(api, Spec::read("camera.inputs"), |api| async move {
                Ok(Done::Read(api.camera().inputs(&api.cx()).await?))
            })
        };
        for done in self.feed.poll(ctx, read) {
            match done {
                Ok(done) => self.finish(done),
                Err(failure) => {
                    self.unread = Some(failure.to_string());
                    // the answer does not say whose it is
                    self.kept.values_mut().for_each(|kept| kept.is_busy = false);
                }
            }
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.unread = Some(error);
        }
        if self.cameras.is_empty() && !inputs.iter().any(|input| self.claims(input)) {
            // the panel lists a camera that is plugged in, which reads again
            return;
        }
        let is_open = |camera: &CameraInputOwned| matches!(camera.state, CameraState::Open | CameraState::Recording | CameraState::Waiting);
        let every = if self.cameras.iter().any(is_open) { LIVE } else { REREAD };
        self.feed.read_within(ctx, Duration::from(every));
    }

    fn set_up(&mut self, ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
        let source = &input.source.source;
        let Some(camera) = self.camera(source).cloned() else {
            ui.muted_label("Reading the camera…");
            return None;
        };
        let is_closed = matches!(camera.state, CameraState::Closed);
        let why = words::why_not(&camera);
        let off = why.as_deref().or((!is_closed).then_some(IS_OPEN));
        let kept = self.kept.entry(source.role.0.as_str().to_owned()).or_default();
        let off = off.or(kept.is_busy.then_some(BUSY));
        let act = match set_up::set_up(ui, &camera, off, &mut kept.typed)? {
            Chosen::SetUp(set_up) => Act::SetUp(set_up),
            Chosen::Offers => Act::Offers,
        };
        self.send(source, act);
        None
    }

    fn details(&mut self, _ui: &mut Ui, _input: Input<'_>) {}

    fn trouble(&self, _input: Input<'_>) -> Vec<Trouble> {
        // drawn with the picture
        Vec::new()
    }

    fn act(&mut self, _input: Input<'_>, _action: &'static str) {}

    fn level_control(&self, _source: &SourceInfoOwned) -> LevelControl {
        LevelControl::Unknown
    }

    fn picture(&mut self, ui: &mut Ui, input: Input<'_>, place: PicturePlace) -> Option<Ask> {
        let source = &input.source.source;
        self.line(ui, source);
        let ask = self.wrong(ui, source);
        let previewed = self.camera(source).filter(|camera| camera.previews);
        let codec = previewed.and_then(|camera| camera.format).map(|format| format.codec);
        if previewed.is_none() {
            // the next preview starts without the last picture of this one
            if let Some(kept) = self.kept.get_mut(source.role.0.as_str()) {
                kept.preview = Preview::default();
            }
        } else if codec == Some(CameraCodec::H264) {
            ui.muted_label(NO_PICTURE);
        } else if place != PicturePlace::RowBeside {
            let kept = self.kept.entry(source.role.0.as_str().to_owned()).or_default();
            kept.preview.ui(ui, (&self.api, &self.commands), (source, input.source.name.as_str()));
        }
        ask
    }

    fn note(&self) -> Option<String> {
        self.off.as_ref().map(|why| format!("Cameras are off: {why}"))
    }

    fn why_not(&self, source: &SourceInfoOwned) -> Option<String> {
        words::why_not(self.camera(&source.source)?)
    }
}
