//! A view as a video: the part of the export window that asks how its playhead moves, shows one frame small and has the
//! app draw the rest (PLAT-83).
//!
//! `picture.video.render` draws it off screen, as it does for an agent: no view moves. The file goes to the folder of the
//! person's videos, so the window asks for no path.

mod choices;
mod plan;

use crate::button::Button;
use crate::model::{TASK, taken};
use crate::picture::{DrawsPicture, Thumb, sides};
use crate::request::{ExportRequest, ExportSource, FilmView};
use crate::running::{Ended, Running, Says};
use crate::saving::Last;
use crate::span::SpanPick;
use egui::{Context, Ui, Vec2};
use egui_wgpu::RenderState;
use plan::{Moment, Plan};
use sw_api::Caller;
use sw_api::sw_picture_api::video::{RENDER_SCALE_MAX, Rendering, SceneSound, Speed};
use sw_api::sw_session_api::JobId;
use sw_api_types::ww_si::units::Frame;
use sw_api_types::ww_si::{Count, Nanos, Percent};
use sw_api_types::{TimeRange, TrackId};
use sw_panels::{Api, Failed, notice as notices};
use ve_basics::calls::im_promise::Promise;
use ve_theme::props::hint;
use ve_theme::{ActionButton, Answers};

/// What the kind is called, and what a file of it holds.
pub(crate) const WORDS: (&str, &str) = ("Video", "The view as an MP4 video, its playhead moving over the span");
/// Why the web build makes no video.
#[cfg(target_arch = "wasm32")]
const NO_FILMS: Option<&str> = Some("Only the desktop app makes videos");
#[cfg(not(target_arch = "wasm32"))]
const NO_FILMS: Option<&str> = None;
/// The frames a second offered.
const RATES: [Count<Frame, u8>; 3] = [Count::new(10), Count::new(30), Count::new(60)];
/// What a view that follows shows at first: this part of the span.
const FOLLOWED_PART: u64 = 10;
/// The sort the scale of a video is kept for.
const SCALE: &str = "film.scale";
/// The sort the way a lane's view follows is kept for.
const FOLLOWS: &str = "film.follows";
/// The way a view follows, as it is kept; the length it shows goes after it.
const KEPT_FOLLOWS: &str = "follows";
/// What the window says of the job.
const SAYS: Says = Says {
    waits: "The video being drawn",
    stop: ("Stop", "Stops the drawing and leaves no file"),
    background: ("In the background", "Closes this window; a notice tells when the video is ready"),
};

/// Why `request` has no video; `None` where it has one.
pub(crate) fn off(request: &ExportRequest) -> Option<&'static str> {
    NO_FILMS.or(request.film.as_ref().err().copied())
}

/// What the video of `request` is called.
pub(crate) fn title(request: &ExportRequest) -> Option<&str> {
    Some(request.picture.views.first()?.title.as_str())
}

/// What all of a video of `request` covers where that is more than the track.
pub(crate) fn extent(request: &ExportRequest) -> Option<TimeRange> {
    match request.film {
        Ok(FilmView::Xy(_) | FilmView::Robot { .. }) => request.picture.views.first()?.extent,
        Ok(FilmView::Lane(_)) | Err(_) => None,
    }
}

/// What the window has chosen beside the settings of the video.
pub(crate) struct Asked<'a> {
    view: Result<FilmView, &'static str>,
    span: Result<TimeRange, String>,
    /// The source whose sound is the video's own.
    heard: Option<&'a ExportSource>,
}

impl<'a> Asked<'a> {
    /// The video of `request` over the `span` of `source`.
    pub(crate) fn of(request: &'a ExportRequest, (source, span): (&ExportSource, &SpanPick)) -> Self {
        let span = match extent(request) {
            Some(extent) => span.within(extent, source, &request.spans),
            None => span.whole(source, &request.spans),
        };
        Self { view: request.film.clone(), span, heard: request.sources.first() }
    }

    /// The track across of an XY view of two tracks: neither of them alone is what the video shows.
    fn across(&self) -> Option<TrackId> {
        match &self.view {
            Ok(FilmView::Xy(pair)) => (pair.x.track != pair.y.track).then_some(pair.x.track),
            Ok(FilmView::Lane(_) | FilmView::Robot { .. }) | Err(_) => None,
        }
    }

    /// Whether the video has a sound of its own.
    fn is_sound(&self) -> bool {
        self.lanes().is_none() && self.across().is_none() && self.heard.is_some_and(|source| source.is_sound)
    }

    /// The other lanes that are a sound.
    fn sounds(&self) -> Vec<(TrackId, &'a str)> {
        let Some(source) = self.heard else { return Vec::new() };
        let across = self.across().filter(|_| source.is_sound).map(|track| (track, source.name.as_str()));
        let others = source.sounds.iter().map(|(track, name)| (*track, name.as_str()));
        across.into_iter().chain(others).collect()
    }

    /// The lanes that can be drawn below a robot, with their names; `None` where the video is of something else.
    fn lanes(&self) -> Option<&[(TrackId, String)]> {
        match &self.view {
            Ok(FilmView::Robot { lanes, .. }) => Some(lanes),
            Ok(FilmView::Lane(_) | FilmView::Xy(_)) | Err(_) => None,
        }
    }

    const fn is_xy(&self) -> bool {
        matches!(self.view, Ok(FilmView::Xy(_)))
    }

    /// The sort the frames a second are kept for: an XY view needs more of them than a lane.
    const fn rate_sort(&self) -> &'static str {
        if self.is_xy() { "film.rate.xy" } else { "film.rate.lane" }
    }
}

/// What is heard in the video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Own,
    Other,
    Nothing,
}

/// How far the video is.
#[derive(Default)]
enum Stage {
    /// The person chooses.
    #[default]
    Choosing,
    /// The app is asked for it.
    Starting(Option<Promise<JobId, Failed>>),
    /// Its job runs.
    Running(Box<Running>),
}

/// The export of a video.
pub(crate) struct FilmPart {
    points: Vec2,
    /// The rate, the speed and the scale chosen; its sound is [Self::sound].
    how: Rendering,
    /// What is heard at the speed of the recording; `None` until the person says: its own sound where it is one.
    heard: Option<Heard>,
    /// The lane heard as [Heard::Other].
    other: Option<TrackId>,
    /// Whether the view of a lane moves along with the playhead.
    follows: bool,
    /// The lane drawn below a robot; `None` until the person says: the one the view offers first.
    beside: Option<Option<TrackId>>,
    /// The time a view that follows shows at once; `None` until the person says: a part of the span.
    shown: Option<Nanos<u64>>,
    /// Whether what was chosen last is read.
    remembered: bool,
    /// The frame the preview shows.
    moment: Moment,
    thumb: Thumb,
    /// Whether this window has no GPU to draw with.
    is_undrawable: bool,
    stage: Stage,
    /// Whether the job goes on without the window.
    background: bool,
    /// Why the last step failed.
    failed: Option<String>,
}

impl FilmPart {
    /// The video of the view of `request`, as large as its first picture.
    pub(crate) fn new(request: &ExportRequest) -> Self {
        let rate = if matches!(request.film, Ok(FilmView::Xy(_))) { 60 } else { 30 };
        Self {
            points: sides(request.picture.views.first().map_or(Vec2::ZERO, |view| view.points)),
            how: plan::drawn_at(Count::new(rate)),
            heard: None,
            other: None,
            follows: false,
            beside: None,
            shown: None,
            remembered: false,
            moment: Moment::Middle,
            thumb: Thumb::default(),
            is_undrawable: false,
            stage: Stage::Choosing,
            background: false,
            failed: None,
        }
    }

    /// Why the last step failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Whether the job goes on without the window.
    pub(crate) const fn in_background(&self) -> bool {
        self.background
    }

    /// Whether the video is drawn now.
    pub(crate) const fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Running(_))
    }

    /// The window was closed over it: a job goes on; whether one does.
    pub(crate) const fn dismissed(&mut self) -> bool {
        self.background = matches!(self.stage, Stage::Running(_) | Stage::Starting(_));
        self.background
    }

    /// Lets go of the preview while something else is exported.
    pub(crate) fn rest(&mut self) {
        self.thumb = Thumb::default();
    }

    /// Takes what was chosen for the last video, once.
    fn remember(&mut self, ctx: &Context, asked: &Asked<'_>) {
        if std::mem::replace(&mut self.remembered, true) {
            return;
        }
        let number = |sort| Last::Format(sort).read(ctx).and_then(|kept| kept.parse::<u8>().ok());
        if let Some(rate) = number(asked.rate_sort()).map(Count::new).filter(|rate| RATES.contains(rate)) {
            self.how.rate = rate;
        }
        if let Some(scale) = number(SCALE).map(Percent::new).filter(|scale| scale.get() > 0 && *scale <= RENDER_SCALE_MAX) {
            self.how.scale = scale;
        }
        if let Some(length) = Last::Format(FOLLOWS).read(ctx).as_deref().and_then(|kept| kept.strip_prefix(KEPT_FOLLOWS)) {
            self.follows = true;
            self.shown = length.trim().parse().ok().filter(|length| *length > 0).map(Nanos::new);
        }
    }

    /// Keeps the way the view follows for the next video.
    fn keep_follows(&self, ctx: &Context) {
        let kept = match (self.follows, self.shown) {
            (false, _) => "whole".to_owned(),
            (true, None) => KEPT_FOLLOWS.to_owned(),
            (true, Some(shown)) => format!("{KEPT_FOLLOWS} {}", shown.get()),
        };
        Last::Format(FOLLOWS).keep(ctx, kept);
    }

    /// The lane drawn below the robot of a video of one.
    fn beside(&self, asked: &Asked<'_>) -> Option<TrackId> {
        let first = if let Ok(FilmView::Robot { beside, .. }) = &asked.view {
            *beside
        } else {
            None
        };
        self.beside.unwrap_or(first)
    }

    /// Whether the video has a lane, whose view can follow the playhead.
    fn has_lane(&self, asked: &Asked<'_>) -> bool {
        match &asked.view {
            Ok(FilmView::Robot { .. }) => self.beside(asked).is_some(),
            _ => !asked.is_xy(),
        }
    }

    /// The time a view that follows shows at once of `span`.
    fn shown_of(&self, span: TimeRange) -> Nanos<u64> {
        let length = u64::try_from(span.end.raw().saturating_sub(span.start.raw())).unwrap_or_default();
        self.shown.unwrap_or_else(|| Nanos::new((length / FOLLOWED_PART).max(1)))
    }

    /// What is heard at the speed of the recording.
    fn heard(&self, asked: &Asked<'_>) -> Heard {
        self.heard.unwrap_or(if asked.is_sound() { Heard::Own } else { Heard::Nothing })
    }

    /// The sound of the video: none at another speed than the recording's.
    fn sound(&self, asked: &Asked<'_>) -> SceneSound {
        if self.how.speed != Speed::RECORDED {
            return SceneSound::Silent;
        }
        match self.heard(asked) {
            Heard::Own => SceneSound::Own,
            Heard::Other => plan::sound_of(self.other),
            Heard::Nothing => SceneSound::Silent,
        }
    }

    /// The video as chosen; why there is none.
    fn plan(&self, asked: &Asked<'_>) -> Result<Plan, String> {
        let mut view = asked.view.clone().map_err(ToOwned::to_owned)?;
        if let FilmView::Robot { beside, .. } = &mut view {
            *beside = self.beside(asked);
        }
        let span = asked.span.clone()?;
        let follows = self.follows.then(|| self.shown_of(span));
        let how = Rendering { sound: self.sound(asked), ..self.how };
        Ok(Plan::new(view, (span, follows), self.points, how))
    }

    /// Does what `button` says; `false` when that closes the window.
    pub(crate) fn act(&mut self, button: Button, api: &Api, asked: &Asked<'_>) -> bool {
        match button {
            Button::Export => self.start(api, asked),
            Button::Background => self.background = true,
            Button::Stop => {
                if let Stage::Running(running) = &mut self.stage {
                    running.stop(api);
                }
            }
            Button::Close => return false,
            // A video has no settings to keep, no path and nothing for the clipboard.
            Button::Copy | Button::Keep | Button::Replace | Button::OtherFile => {}
        }
        true
    }

    /// Asks the app for the video.
    fn start(&mut self, api: &Api, asked: &Asked<'_>) {
        self.failed = None;
        // the button is off where there is no plan
        let Ok(plan) = self.plan(asked) else { return };
        let start = sw_panels::spawn(api, TASK, move |caller| render(caller, plan));
        self.stage = Stage::Starting(Some(start));
    }

    /// Takes the answers that came and draws the preview; `false` once the job ended and nothing is left to say.
    pub(crate) fn poll(
        &mut self,
        ctx: &Context,
        (api, state): (&Api, Option<&RenderState>),
        asked: &Asked<'_>,
        view: &mut dyn DrawsPicture,
    ) -> bool {
        self.remember(ctx, asked);
        match std::mem::take(&mut self.stage) {
            Stage::Choosing => self.thumb_due(ctx, state, asked, view),
            Stage::Starting(mut start) => {
                ctx.request_repaint();
                match taken(&mut start) {
                    Some(Ok(job)) => {
                        // the app draws the frames: the preview has done its part
                        self.rest();
                        self.stage = Stage::Running(Box::new(Running::new(job)));
                    }
                    Some(Err(error)) => self.back(format!("No video was made: {error}")),
                    None => self.stage = Stage::Starting(start),
                }
            }
            Stage::Running(running) => return self.follow((ctx, api), running),
        }
        true
    }

    /// Follows the job; `false` once it ended well, was stopped or went out of sight.
    fn follow(&mut self, (ctx, api): (&Context, &Api), mut running: Box<Running>) -> bool {
        match running.follow(ctx, api) {
            None => self.stage = Stage::Running(running),
            // the notice of the clip tells of the file
            Some(Ended::Written) => return false,
            Some(Ended::Stopped) => {
                notices::raise(ctx, "Video stopped", "No file was left behind");
                return false;
            }
            Some(Ended::Lost(why)) => {
                notices::raise(ctx, "Video goes on unseen", format!("{why}. A notice tells when it is ready"));
                return false;
            }
            Some(Ended::Failed(why)) => self.back(format!("No video was made: {why}")),
        }
        true
    }

    /// Goes back to the choices, shown again, which say `why`.
    fn back(&mut self, why: String) {
        (self.stage, self.background) = (Stage::Choosing, false);
        self.failed = Some(why);
    }

    /// Draws the preview where what is chosen changed.
    fn thumb_due(&mut self, ctx: &Context, state: Option<&RenderState>, asked: &Asked<'_>, view: &mut dyn DrawsPicture) {
        self.is_undrawable = state.is_none();
        let Some(state) = state else { return };
        let plan = self.plan(asked).ok().filter(|plan| plan.fault().is_none());
        let of = plan.map(|plan| (plan.frame(self.moment), self.points, None));
        self.thumb.frame((ctx, state), of, String::new(), view);
    }

    /// Why the video cannot be made as chosen.
    fn blocked(&self, asked: &Asked<'_>) -> Option<String> {
        if matches!(self.stage, Stage::Starting(_)) {
            return Some("The video starts".to_owned());
        }
        let fault = match self.plan(asked) {
            Ok(plan) => plan.fault(),
            Err(why) => Some(why),
        };
        let undrawable = self.is_undrawable.then(|| "This window draws without the GPU interface a video needs".to_owned());
        let fault = fault.or(undrawable);
        fault.or_else(|| self.thumb.failed().map(ToOwned::to_owned))
    }

    /// Why it cannot be made, and the buttons.
    pub(crate) fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>, asked: &Asked<'_>) {
        let why = self.blocked(asked);
        if let Some(why) = &why {
            hint(ui, why.as_str());
        }
        answers.button(ActionButton::new("Close", "Makes no video"), Button::Close);
        let export = ActionButton::new("Export", "Draws the video frame by frame; the app stays free for other work");
        answers.button(export.primary().disabled_because(why), Button::Export);
    }

    /// How far the video is, and the ways to stop it or to leave it alone.
    pub(crate) fn working(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        let Stage::Running(running) = &self.stage else { return };
        let now = match running.told() {
            "" | plan::QUEUED => "The video waits to be drawn".to_owned(),
            phase => plan::phase_words(phase),
        };
        running.ui_as(ui, answers, &now, &SAYS);
    }
}

/// Has the app draw the video of `plan`; its job.
async fn render(caller: Caller, plan: Plan) -> Result<JobId, Failed> {
    let rendered = caller.picture().video().render(&caller.cx(), plan.scene, plan.how).await?;
    Ok(rendered.job)
}
