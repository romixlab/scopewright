//! A view as a picture: the part of the export window that asks for its size, shows it small and writes the file (TL-61).
//!
//! A picture needs what the app paints: the view is laid out again off screen, drawn and read back over frames, and
//! written on a thread of its own. `picture.take` has the app draw the same view for an agent.

mod choices;
mod thumb;
mod writing;

use crate::model::{TASK, taken};
use crate::request::{PictureOf, PictureRequest, PictureView};
use crate::saving::{Last, file_name, with_extension};
use crate::window::Button;
use egui::{Color32, Context, Theme, Ui, Vec2, vec2};
use egui_wgpu::RenderState;
use eventfull_export_picture::{
    Drawing, ExportError, Offscreen, PICTURE_SIDE_MAX, PictureError, PictureFact, PictureSize, Pixels, Readback, Readiness,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;
use sw_api_types::TimeRange;
use sw_panels::{Api, Failed, notice as notices};
use thumb::Thumb;
use ve_basics::calls::im_promise::Promise;
use ve_theme::loading::{ProgressRing, Spinner};
use ve_theme::props::{PropertyRow, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Tokens, Tone};
use writing::{Content, Writing};

/// The shortest side a view is laid out at, in points: below it no axis has room.
const SIDE_MIN: f32 = 100.0;
/// The scale first offered: sharp on paper.
const SCALE_FIRST: f32 = 2.0;
/// Why the web build writes no file.
#[cfg(target_arch = "wasm32")]
const NO_FILES: Option<&str> = Some("A web page writes no files");
#[cfg(not(target_arch = "wasm32"))]
const NO_FILES: Option<&str> = None;

/// The sort the format of a picture is kept for.
const SORT: &str = "picture";

/// A view that draws pictures of itself. It goes with its window to another thread.
pub trait DrawsPicture: Send {
    /// Sets the view up to draw `of`, from anew.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw.
    fn begin(&mut self, of: PictureOf) -> Result<(), String>;

    /// Draws the whole of `ui` with `state` and says whether it has loaded all it shows. It is called once a frame while the
    /// picture is laid out, in an egui context of its own.
    fn draw(&mut self, ui: &mut Ui, state: &RenderState) -> Readiness;

    /// Why it will never have all it shows, in words, once that is known.
    fn failed(&self) -> Option<String> {
        None
    }
}

/// The picture chosen, as the window has it.
pub(crate) struct Shown<'a> {
    pub(crate) views: &'a PictureRequest,
    /// The span; `None` where the view is drawn as it stood; or why there is none.
    pub(crate) span: Result<Option<TimeRange>, String>,
}

/// The kind of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Png,
    Svg,
}

impl Format {
    const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
        }
    }

    /// The format `label` is of.
    fn named(label: &str) -> Option<Self> {
        [Self::Png, Self::Svg].into_iter().find(|format| format.label() == label)
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// The colours of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Shown,
    Paper,
}

/// How far the picture is.
#[derive(Default)]
enum Stage {
    /// The person chooses.
    #[default]
    Choosing,
    /// Whether the file is there already is looked up.
    Looking(Option<Promise<bool, Failed>>),
    /// It is there: the person says whether to write over it.
    Exists,
    /// The view is laid out, a pass a frame, until it has loaded what it shows.
    Layout(Box<Offscreen>),
    /// The GPU draws it.
    Reading(Box<Readback>, Option<Box<Drawing>>),
    /// A thread writes the file.
    Writing(Writing),
}

/// The export of a picture.
pub(crate) struct PicturePart {
    /// The view drawn, of the request's.
    view: usize,
    /// `None` until the format last chosen is read.
    format: Option<Format>,
    look: Look,
    points: Vec2,
    scale: f32,
    path: String,
    /// The path the window filled in itself: another view gets another name.
    suggested: String,
    /// The path the system's dialog answered: it asked about a file already there itself.
    confirmed: Option<String>,
    browsing: Option<Promise<Option<PathBuf>, Failed>>,
    stage: Stage,
    /// The picture small, as the preview.
    thumb: Thumb,
    /// The parts of the last SVG that are pictures, in words.
    pictured: String,
    /// Why the last step failed.
    failed: Option<String>,
}

impl PicturePart {
    /// The export of the first picture of `request`.
    pub(crate) fn new(request: &PictureRequest) -> Self {
        let mut part = Self {
            view: 0,
            format: None,
            look: Look::Shown,
            points: Vec2::splat(SIDE_MIN),
            scale: SCALE_FIRST,
            path: String::new(),
            suggested: String::new(),
            confirmed: None,
            browsing: None,
            stage: Stage::Choosing,
            thumb: Thumb::default(),
            pictured: String::new(),
            failed: None,
        };
        part.view_changed(request);
        part
    }

    /// Takes the size and the name of the view chosen.
    fn view_changed(&mut self, request: &PictureRequest) {
        let Some(view) = request.views.get(self.view) else { return };
        let side = |points: f32| {
            if points.is_finite() {
                points.round().clamp(SIDE_MIN, PICTURE_SIDE_MAX as f32)
            } else {
                SIDE_MIN
            }
        };
        self.points = vec2(side(view.points.x), side(view.points.y));
        let name = format!("{}.{}", file_name(&view.title), self.format().extension());
        if self.path == self.suggested {
            self.path.clone_from(&name);
        }
        self.suggested = name;
    }

    fn format(&self) -> Format {
        self.format.unwrap_or(Format::Png)
    }

    /// Takes the format last chosen for a picture, once.
    fn remember(&mut self, ctx: &Context) {
        if self.format.is_none() {
            let last = Last::Format(SORT).read(ctx).and_then(|label| Format::named(&label));
            self.turn_to(last.unwrap_or(Format::Png));
        }
    }

    fn turn_to(&mut self, format: Format) {
        let extensions = (self.format().extension(), format.extension());
        self.path = with_extension(&self.path, extensions);
        self.suggested = with_extension(&self.suggested, extensions);
        self.confirmed = None;
        self.format = Some(format);
    }

    /// What the picture is called.
    pub(crate) fn title<'a>(&self, request: &'a PictureRequest) -> Option<&'a str> {
        Some(request.views.get(self.view)?.title.as_str())
    }

    /// Why the view chosen takes no span; `None` where it does.
    pub(crate) fn no_span(&self, request: &PictureRequest) -> Option<&'static str> {
        request.views.get(self.view)?.no_span
    }

    /// What all of the picture covers where that is more than the track.
    pub(crate) fn extent(&self, request: &PictureRequest) -> Option<TimeRange> {
        request.views.get(self.view)?.extent
    }

    /// Why the last step failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Whether the file is made now.
    pub(crate) const fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Layout(_) | Stage::Reading(..) | Stage::Writing(_))
    }

    /// Lets go of the preview while something else is exported.
    pub(crate) fn rest(&mut self) {
        self.thumb = Thumb::default();
    }

    /// Stops the work; the window stays.
    pub(crate) fn stop(&mut self) -> bool {
        match &self.stage {
            // The thread says when it stopped: until then the file may still appear.
            Stage::Writing(writing) => writing.stop.store(true, Ordering::Relaxed),
            _ => self.stage = Stage::Choosing,
        }
        true
    }

    /// Does what `button` says; `false` when that closes the window.
    pub(crate) fn act(
        &mut self,
        button: Button,
        (ctx, api, state): (&Context, &Api, Option<&RenderState>),
        shown: &Shown<'_>,
        view: &mut dyn DrawsPicture,
    ) -> bool {
        match button {
            Button::Export if self.confirmed.as_ref() == Some(&self.path) => self.start(ctx, state, shown, view),
            Button::Export => {
                self.failed = None;
                if let Ok(path) = whole(&self.path, Last::Folder.read(ctx)) {
                    let look = async move { path.try_exists().map_err(|error| Failed::new(error.to_string())) };
                    self.stage = Stage::Looking(Some(sw_panels::spawn(api, TASK, move |_caller| look)));
                }
            }
            Button::Replace => self.start(ctx, state, shown, view),
            Button::OtherFile => self.stage = Stage::Choosing,
            Button::Stop => return self.stop(),
            Button::Close => return false,
            // A picture has no settings to keep, and the view itself copies.
            Button::Copy | Button::Keep | Button::Background => {}
        }
        true
    }

    /// Takes the answers that came and does the next step; `false` once the file is written.
    pub(crate) fn poll(&mut self, ctx: &Context, state: Option<&RenderState>, shown: &Shown<'_>, view: &mut dyn DrawsPicture) -> bool {
        self.remember(ctx);
        if let Some(Ok(Some(path))) = taken(&mut self.browsing) {
            self.path = path.to_string_lossy().into_owned();
            self.confirmed = Some(self.path.clone());
        }
        if self.browsing.is_some() || !matches!(self.stage, Stage::Choosing | Stage::Exists) {
            ctx.request_repaint();
        }
        match std::mem::take(&mut self.stage) {
            Stage::Looking(look) => self.looked((ctx, state), look, shown, view),
            Stage::Layout(offscreen) => {
                let next = self.lay_out(ctx, offscreen, (shown, view));
                self.next(next);
            }
            Stage::Reading(readback, drawing) => {
                let next = self.read(ctx, (readback, drawing), shown);
                self.next(next);
            }
            Stage::Writing(writing) => return self.follow(ctx, writing),
            still @ (Stage::Choosing | Stage::Exists) => {
                self.stage = still;
                self.thumb_due(ctx, state, shown, view);
            }
        }
        true
    }

    /// Starts once `look` says that no file is there, or asks about the one that is.
    fn looked(
        &mut self,
        (ctx, state): (&Context, Option<&RenderState>),
        mut look: Option<Promise<bool, Failed>>,
        shown: &Shown<'_>,
        view: &mut dyn DrawsPicture,
    ) {
        match taken(&mut look) {
            Some(Ok(false)) => self.start(ctx, state, shown, view),
            Some(Ok(true)) => self.stage = Stage::Exists,
            Some(Err(error)) => self.failed = Some(format!("The file cannot be written there: {error}")),
            None => self.stage = Stage::Looking(look),
        }
    }

    /// Goes on to `next`, or back to the choices, which say why.
    fn next(&mut self, next: Result<Stage, String>) {
        match next {
            Ok(stage) => self.stage = stage,
            Err(why) => self.failed = Some(format!("No picture was made: {why}")),
        }
    }

    /// Draws the preview where what is chosen changed.
    fn thumb_due(&mut self, ctx: &Context, state: Option<&RenderState>, shown: &Shown<'_>, view: &mut dyn DrawsPicture) {
        let Some(state) = state else { return };
        let of = shown.span.clone().ok().map(|span| PictureOf { view: self.view, span });
        let of = of.filter(|_| self.size(Some(state)).is_ok());
        let caption = shown.view(self.view).map(|view| caption(&facts(view, shown))).unwrap_or_default();
        self.thumb.frame((ctx, state), of.map(|of| (of, self.points, self.theme())), caption, view);
    }

    /// The theme of the picture; `None`: that of the window.
    fn theme(&self) -> Option<Theme> {
        (self.look == Look::Paper).then_some(Theme::Light)
    }

    /// Sets the view up off screen.
    fn start(&mut self, ctx: &Context, state: Option<&RenderState>, shown: &Shown<'_>, view: &mut dyn DrawsPicture) {
        (self.failed, self.stage) = (None, Stage::Choosing);
        self.pictured.clear();
        // the view draws one picture at a time
        self.rest();
        let next = self.size(state).and_then(|(size, state)| {
            let span = shown.span.clone()?;
            let drawn = shown.view(self.view).ok_or_else(|| "The view offers no picture".to_owned())?;
            view.begin(PictureOf { view: self.view, span })?;
            let offscreen = offscreen(ctx, (state, size), self.theme(), caption(&facts(drawn, shown)))?;
            Ok(Stage::Layout(Box::new(offscreen)))
        });
        if next.is_ok()
            && let Some(folder) = Path::new(&self.path).parent().filter(|folder| folder.is_absolute()).and_then(Path::to_str)
        {
            Last::Folder.keep(ctx, folder.to_owned());
        }
        self.next(next);
        ctx.request_repaint();
    }

    /// Runs one pass of the view, and has it drawn once it is ready.
    fn lay_out(
        &mut self,
        ctx: &Context,
        mut offscreen: Box<Offscreen>,
        (shown, view): (&Shown<'_>, &mut dyn DrawsPicture),
    ) -> Result<Stage, String> {
        let words = |error: PictureError| error.to_string();
        let now = core::time::Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default();
        let Some(painted) = offscreen.layout(now, &mut |ui, state| view.draw(ui, state)).map_err(words)? else {
            return Ok(Stage::Layout(offscreen));
        };
        if self.format() == Format::Png {
            let readback = offscreen.render(painted.shapes, painted.ground);
            return Ok(Stage::Reading(Box::new(readback), None));
        }
        let mut drawing = Drawing::new(painted.shapes, offscreen.size(), painted.ground, &offscreen.fonts()).map_err(words)?;
        self.pictured = drawing.pictured().map(|part| part.to_string()).collect::<Vec<_>>().join(", ");
        if !drawing.needs_pixels() {
            return self.write(ctx, (None, Some(Box::new(drawing))), shown).map(Stage::Writing);
        }
        let readback = offscreen.render(drawing.take_raster(), Color32::TRANSPARENT);
        Ok(Stage::Reading(Box::new(readback), Some(Box::new(drawing))))
    }

    /// Asks the GPU for the picture, and has it written once it is there.
    fn read(
        &self,
        ctx: &Context,
        (mut readback, drawing): (Box<Readback>, Option<Box<Drawing>>),
        shown: &Shown<'_>,
    ) -> Result<Stage, String> {
        match readback.poll().map_err(|error| error.to_string())? {
            Some(pixels) => self.write(ctx, (Some(pixels), drawing), shown).map(Stage::Writing),
            None => Ok(Stage::Reading(readback, drawing)),
        }
    }

    /// Starts the thread that writes the file.
    fn write(
        &self,
        ctx: &Context,
        (pixels, drawing): (Option<Pixels>, Option<Box<Drawing>>),
        shown: &Shown<'_>,
    ) -> Result<Writing, String> {
        let view = shown.view(self.view).ok_or_else(|| "The view offers no picture".to_owned())?;
        let content = Content {
            path: whole(&self.path, Last::Folder.read(ctx))?,
            pixels,
            drawing,
            title: view.title.clone(),
            facts: facts(view, shown),
            scale: self.scale,
        };
        Writing::start(content)
    }

    /// Follows the thread; `false` once the file is written.
    fn follow(&mut self, ctx: &Context, writing: Writing) -> bool {
        match writing.ended.try_recv() {
            Err(TryRecvError::Empty) => self.stage = Stage::Writing(writing),
            Ok(Ok(())) => {
                let mut told = format!("Written: {}", self.path);
                if !self.pictured.is_empty() {
                    told = format!("{told}. Pictures inside the SVG: {}", self.pictured);
                }
                notices::raise(ctx, "Exported", told);
                return false;
            }
            Ok(Err(ExportError::Stopped)) => notices::raise(ctx, "Export cancelled", "No file was left behind"),
            Ok(Err(error)) => self.failed = Some(format!("The file was not written: {error}")),
            Err(TryRecvError::Disconnected) => self.failed = Some("The file was not written: its thread ended early".to_owned()),
        }
        true
    }

    /// The size chosen and what draws it; why not, where it cannot be drawn.
    fn size<'a>(&self, state: Option<&'a RenderState>) -> Result<(PictureSize, &'a RenderState), String> {
        let state = state.ok_or_else(|| "This window draws without the GPU interface a picture needs".to_owned())?;
        let size = PictureSize::new(self.points, self.scale).map_err(|error| error.to_string())?;
        size.fits(&state.device.limits()).map_err(|error| error.to_string())?;
        Ok((size, state))
    }

    /// Which of the view's pictures, where it has several.
    pub(crate) fn view_ui(&mut self, ui: &mut Ui, request: &PictureRequest) {
        if request.views.len() < 2 {
            return;
        }
        let before = self.view;
        PropertyRow::new("Of").tooltip("What the picture shows").inline().show(ui, |ui| {
            let choice = Segmented::new(&mut self.view).id_salt("sw_export_ui.picture.view");
            let views = request.views.iter().enumerate();
            views.fold(choice, |choice, (at, view)| choice.item(at, view.label, view.about)).show(ui);
        });
        if self.view != before {
            self.view_changed(request);
        }
    }

    /// What failed or is asked, and the buttons that go with it.
    pub(crate) fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>, (shown, state): (&Shown<'_>, Option<&RenderState>)) {
        if matches!(self.stage, Stage::Exists) {
            notice(ui, Tone::Warn, format!("{} is there already.", self.path));
            answers.button(ActionButton::new("Another name", "Leaves that file as it is"), Button::OtherFile);
            answers.button(ActionButton::new("Replace file", "Writes over that file").danger(), Button::Replace);
            return;
        }
        let looking = matches!(self.stage, Stage::Looking(_)).then(|| "The export starts".to_owned());
        let span = || shown.span.clone().err().or_else(|| self.thumb.failed().map(ToOwned::to_owned));
        let blocked = || {
            span()
                .or_else(|| self.size(state).err())
                .or_else(|| whole(&self.path, Last::Folder.read(ui.ctx())).err())
        };
        let why = NO_FILES.map(ToOwned::to_owned).or(looking).or_else(blocked);
        if let Some(why) = &why {
            hint(ui, why.as_str());
        }
        answers.button(ActionButton::new("Close", "Makes no picture"), Button::Close);
        let export = ActionButton::new("Export", "Writes the file; it appears once it is whole");
        answers.button(export.primary().disabled_because(why), Button::Export);
    }

    /// How far the work is, and the way to stop it.
    pub(crate) fn working(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        let writing = match &self.stage {
            Stage::Writing(writing) => Some(writing),
            _ => None,
        };
        working(ui, answers, writing);
    }
}

impl<'a> Shown<'a> {
    /// The view at `at` of those offered.
    fn view(&self, at: usize) -> Option<&'a PictureView> {
        self.views.views.get(at)
    }
}

/// Where the picture of `view` is from, with the span it is drawn over.
fn facts(view: &PictureView, shown: &Shown<'_>) -> Vec<PictureFact> {
    let span = shown.span.as_ref().ok().copied().flatten();
    let span = span.map(|span| PictureFact { name: "Session time".to_owned(), value: crate::span::words(span) });
    view.facts.iter().cloned().chain(span).collect()
}

/// An egui context off screen that looks like `ctx`, `caption` below what it draws.
pub(crate) fn offscreen(
    ctx: &Context,
    (state, size): (&RenderState, PictureSize),
    theme: Option<Theme>,
    caption: String,
) -> Result<Offscreen, String> {
    let offscreen = Offscreen::new(ctx, state, size, theme, caption).map_err(|error| error.to_string())?;
    for theme in [Theme::Dark, Theme::Light] {
        Tokens::of(ctx, theme).apply(offscreen.context(), theme);
    }
    Ok(offscreen)
}

/// How far the work is, and the way to stop it.
fn working(ui: &mut Ui, answers: &mut Answers<Button>, writing: Option<&Writing>) {
    ui.horizontal(|ui| {
        if let Some(writing) = writing {
            let done = f32::from(writing.permille.load(Ordering::Relaxed)) / 1000.0;
            ui.add(ProgressRing::new(done).waiting_for("The file being written"));
            ui.label("Writing the file; it appears once it is whole.");
        } else {
            ui.add(Spinner::new().waiting_for("The view being drawn"));
            ui.label("Drawing the view at the size asked.");
        }
    });
    let sent = writing.is_some_and(|writing| writing.stop.load(Ordering::Relaxed)).then_some("The cancel is sent");
    let cancel = ActionButton::new("Cancel export", "Stops it and leaves no file");
    answers.button(cancel.disabled_because(sent), Button::Stop);
}

/// `facts` as the line below the view.
fn caption(facts: &[PictureFact]) -> String {
    facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect::<Vec<_>>().join("  ·  ")
}

/// Where the file typed as `path` goes, a name alone into `folder`; why not, where no folder is known.
fn whole(path: &str, folder: Option<String>) -> Result<PathBuf, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Say where the file goes".to_owned());
    }
    let whole = PathBuf::from(folder.unwrap_or_default()).join(path);
    if whole.is_absolute() {
        Ok(whole)
    } else {
        Err("Choose the folder with the system's dialog, or type a whole path".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_alone_goes_into_the_last_folder() {
        let folder = std::env::temp_dir();
        let last = folder.to_str().map(ToOwned::to_owned);
        assert!(last.is_some(), "the test needs a folder with a plain name");
        assert_eq!(whole(" a.png ", last.clone()), Ok(folder.join("a.png")));
        assert!(whole("a.png", None).is_err(), "never into whatever folder the app runs in");
        assert!(whole(" ", last).is_err(), "a folder is no file");
    }

    #[test]
    fn the_line_below_the_view_names_each_fact() {
        let fact = |name: &str, value: &str| PictureFact { name: name.to_owned(), value: value.to_owned() };
        assert_eq!(caption(&[fact("Project", "Bench"), fact("Track", "Hall")]), "Project: Bench  ·  Track: Hall");
        assert_eq!(caption(&[]), "", "without facts the view has the whole picture");
    }

    #[test]
    fn a_view_without_a_size_yet_gets_the_least_one() {
        let view = PictureView {
            label: "Timeline",
            about: "",
            title: "Timeline".to_owned(),
            facts: Vec::new(),
            points: vec2(f32::NAN, 0.0),
            no_span: None,
            extent: None,
        };
        let window = PicturePart::new(&PictureRequest { views: vec![view] });
        assert_eq!(window.points, vec2(SIDE_MIN, SIDE_MIN));
        assert_eq!(window.path, "Timeline.png");
    }
}
