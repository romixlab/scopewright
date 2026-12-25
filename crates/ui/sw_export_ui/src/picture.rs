//! The timeline as a picture: the part of the export window that asks for its size and writes the file (TL-61).
//!
//! A picture needs what the app paints, so it is made here and not by a command: the view is laid out again off screen,
//! drawn and read back over frames, and written on a thread of its own.

use crate::model::{TASK, taken};
use crate::saving::{Last, file_name, picker, with_extension};
use egui::{Color32, Context, Theme, Ui, Vec2, vec2};
use egui_wgpu::RenderState;
use eventfull_export_picture::{
    Drawing, ExportError, Offscreen, PICTURE_SIDE_MAX, PictureError, PictureFact, PictureSize, Pixels, Readback, Readiness,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use sw_panels::{Api, Failed, notice as notices};
use ve_basics::calls::im_promise::Promise;
use ve_theme::loading::{ProgressRing, Spinner};
use ve_theme::props::{PathField, PropertyRow, ScalarField, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Dialog, DialogOutcome, Tokens, Tone};

/// Width of the window, in points.
const WIDTH: f32 = 560.0;
/// Width of a number's field, in points.
const NUMBER_WIDTH: f32 = 120.0;
/// The shortest side a view is laid out at, in points: below it no axis has room.
const SIDE_MIN: f32 = 100.0;
/// The scales offered, in pixels per point.
const SCALES: std::ops::RangeInclusive<f64> = 0.5..=8.0;
/// The scale first offered: sharp on paper.
const SCALE_FIRST: f32 = 2.0;
/// Why the web build writes no file.
#[cfg(target_arch = "wasm32")]
const NO_FILES: Option<&str> = Some("A web page writes no files");
#[cfg(not(target_arch = "wasm32"))]
const NO_FILES: Option<&str> = None;

/// The window goes with its view to an OS window on another thread.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<PictureWindow>();
};

/// What a view offers as a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureRequest {
    /// What it shows; the first name of the file.
    pub title: String,
    /// Where it is from: they stand below the view and in the file.
    pub facts: Vec<PictureFact>,
    /// The size of the view in the window, in points: the size first offered.
    pub points: Vec2,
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

/// What a button of the window answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Export,
    Replace,
    OtherFile,
    Cancel,
    Close,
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

/// The window that makes a picture of a view. It lives as long as the view keeps it.
pub struct PictureWindow {
    request: PictureRequest,
    format: Format,
    look: Look,
    points: Vec2,
    scale: f32,
    path: String,
    /// The path the system's dialog answered: it asked about a file already there itself.
    confirmed: Option<String>,
    browsing: Option<Promise<Option<PathBuf>, Failed>>,
    stage: Stage,
    /// The parts of the last SVG that are pictures, in words.
    pictured: String,
    /// Why the last step failed.
    failed: Option<String>,
}

impl PictureWindow {
    /// The window that asks how a picture of `request` is made.
    pub fn new(request: PictureRequest) -> Self {
        let side = |points: f32| {
            if points.is_finite() {
                points.round().clamp(SIDE_MIN, PICTURE_SIDE_MAX as f32)
            } else {
                SIDE_MIN
            }
        };
        Self {
            format: Format::Png,
            look: Look::Shown,
            points: vec2(side(request.points.x), side(request.points.y)),
            scale: SCALE_FIRST,
            path: format!("{}.{}", file_name(&request.title), Format::Png.extension()),
            request,
            confirmed: None,
            browsing: None,
            stage: Stage::Choosing,
            pictured: String::new(),
            failed: None,
        }
    }

    /// Shows the window for this frame; `false` once it is closed: the caller drops it then.
    ///
    /// `state` is the window's own render state, `None` where it draws without wgpu. `draw` draws the view into the whole
    /// of the `Ui` it is given, with the render state it is given, and says whether it has loaded all it shows. It is
    /// called once a frame while the picture is laid out, in an egui context of its own.
    pub fn show(
        &mut self,
        ctx: &Context,
        (api, state): (&Api, Option<&RenderState>),
        draw: &mut dyn FnMut(&mut Ui, &RenderState) -> Readiness,
    ) -> bool {
        if !self.poll(ctx, state, draw) {
            return false;
        }
        let title = format!("Picture of {}", self.request.title);
        let outcome = Dialog::new("sw_export_ui.picture", title).width(WIDTH).show(ctx, |ui, answers| match &self.stage {
            Stage::Layout(_) | Stage::Reading(..) => working(ui, answers, None),
            Stage::Writing(writing) => working(ui, answers, Some(writing)),
            Stage::Choosing | Stage::Looking(_) | Stage::Exists => {
                self.choices(ui, api);
                self.answers(ui, answers, state);
            }
        });
        match outcome {
            None => true,
            Some(DialogOutcome::Answer(button)) => self.act(button, ctx, (api, state)),
            Some(DialogOutcome::Dismissed) => self.act(Button::Close, ctx, (api, state)),
        }
    }

    /// Does what `button` says; `false` when that closes the window.
    fn act(&mut self, button: Button, ctx: &Context, (api, state): (&Api, Option<&RenderState>)) -> bool {
        match button {
            Button::Export if self.confirmed.as_ref() == Some(&self.path) => self.start(ctx, state),
            Button::Export => {
                self.failed = None;
                if let Ok(path) = whole(&self.path, Last::Folder.read(ctx)) {
                    let look = async move { path.try_exists().map_err(|error| Failed::new(error.to_string())) };
                    self.stage = Stage::Looking(Some(sw_panels::spawn(api, TASK, move |_caller| look)));
                }
            }
            Button::Replace => self.start(ctx, state),
            Button::OtherFile => self.stage = Stage::Choosing,
            Button::Cancel | Button::Close => match &self.stage {
                // The thread says when it stopped: until then the file may still appear.
                Stage::Writing(writing) => writing.stop.store(true, Ordering::Relaxed),
                Stage::Layout(_) | Stage::Reading(..) => self.stage = Stage::Choosing,
                _ => return false,
            },
        }
        true
    }

    /// Takes the answers that came and does the next step; `false` once the file is written.
    fn poll(&mut self, ctx: &Context, state: Option<&RenderState>, draw: &mut dyn FnMut(&mut Ui, &RenderState) -> Readiness) -> bool {
        if let Some(Ok(Some(path))) = taken(&mut self.browsing) {
            self.path = path.to_string_lossy().into_owned();
            self.confirmed = Some(self.path.clone());
        }
        if self.browsing.is_some() || !matches!(self.stage, Stage::Choosing | Stage::Exists) {
            ctx.request_repaint();
        }
        match std::mem::take(&mut self.stage) {
            Stage::Looking(look) => self.looked(ctx, state, look),
            Stage::Layout(offscreen) => {
                let next = self.lay_out(ctx, offscreen, draw);
                self.next(next);
            }
            Stage::Reading(readback, drawing) => {
                let next = self.read(ctx, readback, drawing);
                self.next(next);
            }
            Stage::Writing(writing) => return self.follow(ctx, writing),
            still @ (Stage::Choosing | Stage::Exists) => self.stage = still,
        }
        true
    }

    /// Starts once `look` says that no file is there, or asks about the one that is.
    fn looked(&mut self, ctx: &Context, state: Option<&RenderState>, mut look: Option<Promise<bool, Failed>>) {
        match taken(&mut look) {
            Some(Ok(false)) => self.start(ctx, state),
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

    /// Sets the view up off screen.
    fn start(&mut self, ctx: &Context, state: Option<&RenderState>) {
        (self.failed, self.stage) = (None, Stage::Choosing);
        self.pictured.clear();
        let next = self.size(state).and_then(|(size, state)| {
            let theme = (self.look == Look::Paper).then_some(Theme::Light);
            let offscreen = Offscreen::new(ctx, state, size, theme, caption(&self.request.facts)).map_err(|error| error.to_string())?;
            for theme in [Theme::Dark, Theme::Light] {
                Tokens::of(ctx, theme).apply(offscreen.context(), theme);
            }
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
        draw: &mut dyn FnMut(&mut Ui, &RenderState) -> Readiness,
    ) -> Result<Stage, String> {
        let words = |error: PictureError| error.to_string();
        let now = core::time::Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default();
        let Some(painted) = offscreen.layout(now, draw).map_err(words)? else {
            return Ok(Stage::Layout(offscreen));
        };
        if self.format == Format::Png {
            let readback = offscreen.render(painted.shapes, painted.ground);
            return Ok(Stage::Reading(Box::new(readback), None));
        }
        let mut drawing = Drawing::new(painted.shapes, offscreen.size(), painted.ground, &offscreen.fonts()).map_err(words)?;
        self.pictured = drawing.pictured().map(|part| part.to_string()).collect::<Vec<_>>().join(", ");
        if !drawing.needs_pixels() {
            return self.write(ctx, None, Some(Box::new(drawing))).map(Stage::Writing);
        }
        let readback = offscreen.render(drawing.take_raster(), Color32::TRANSPARENT);
        Ok(Stage::Reading(Box::new(readback), Some(Box::new(drawing))))
    }

    /// Asks the GPU for the picture, and has it written once it is there.
    fn read(&self, ctx: &Context, mut readback: Box<Readback>, drawing: Option<Box<Drawing>>) -> Result<Stage, String> {
        match readback.poll().map_err(|error| error.to_string())? {
            Some(pixels) => self.write(ctx, Some(pixels), drawing).map(Stage::Writing),
            None => Ok(Stage::Reading(readback, drawing)),
        }
    }

    /// Starts the thread that writes the file.
    fn write(&self, ctx: &Context, pixels: Option<Pixels>, drawing: Option<Box<Drawing>>) -> Result<Writing, String> {
        let content = Content {
            path: whole(&self.path, Last::Folder.read(ctx))?,
            pixels,
            drawing,
            title: self.request.title.clone(),
            facts: self.request.facts.clone(),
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

    fn choices(&mut self, ui: &mut Ui, api: &Api) {
        let space = Tokens::of_ui(ui).space;
        let before = self.format;
        PropertyRow::new("Format").tooltip("The kind of the file").inline().show(ui, |ui| {
            Segmented::new(&mut self.format)
                .id_salt("sw_export_ui.picture.format")
                .item(Format::Png, "PNG", "Pixels: looks the same everywhere")
                .item(Format::Svg, "SVG", "Lines and text as shapes: sharp at any size, and a drawing program edits them")
                .show(ui);
        });
        if self.format != before {
            self.path = with_extension(&self.path, (before.extension(), self.format.extension()));
            self.confirmed = None;
        }
        if self.format == Format::Svg {
            hint(
                ui,
                "Waveforms and spectrograms the GPU draws, images and icons are pictures inside the SVG, at the scale below.",
            );
        }
        PropertyRow::new("Size").tooltip("How much room the view is laid out in").inline().show(ui, |ui| {
            let range = f64::from(SIDE_MIN)..=f64::from(PICTURE_SIDE_MAX);
            let width = ScalarField::new(&mut self.points.x).unit("pt").decimals(0).speed(1.0).range(range.clone());
            ui.add(
                width
                    .width(NUMBER_WIDTH)
                    .tooltip("Width of the view, in points of 1/96 inch")
                    .id_salt("sw_export_ui.picture.width"),
            );
            let height = ScalarField::new(&mut self.points.y).unit("pt").decimals(0).speed(1.0).range(range);
            ui.add(
                height
                    .width(NUMBER_WIDTH)
                    .tooltip("Height of the view, in points of 1/96 inch")
                    .id_salt("sw_export_ui.picture.height"),
            );
        });
        PropertyRow::new("Scale").tooltip("How fine the pixels are").inline().show(ui, |ui| {
            let scale = ScalarField::new(&mut self.scale).unit("×").decimals(1).speed(0.05).range(SCALES);
            ui.add(
                scale
                    .width(NUMBER_WIDTH)
                    .tooltip("Pixels per point; 2 is sharp in print")
                    .id_salt("sw_export_ui.picture.scale"),
            );
        });
        if let Ok(size) = PictureSize::new(self.points, self.scale) {
            let [width, height] = size.pixels();
            hint(ui, format!("{width} × {height} pixels"));
        }
        PropertyRow::new("Colours").tooltip("The theme the view is drawn in").inline().show(ui, |ui| {
            Segmented::new(&mut self.look)
                .id_salt("sw_export_ui.picture.look")
                .item(Look::Shown, "As shown", "The theme of this window")
                .item(Look::Paper, "Light for paper", "The light theme, whichever the window has")
                .show(ui);
        });
        ui.add_space(space.s);
        self.path_ui(ui, api);
    }

    /// Where the file goes: typed, or asked with the system's dialog.
    fn path_ui(&mut self, ui: &mut Ui, api: &Api) {
        let shown = PathField::new(&mut self.path)
            .label("File")
            .placeholder("A name, or a whole path")
            .tooltip("Where the file goes. A name alone is in the folder of the last export.")
            .browse("Ask with the system's dialog")
            .disabled_because(NO_FILES)
            .id_salt("sw_export_ui.picture.path")
            .show(ui);
        if let (true, Some(picker)) = (shown.browse && self.browsing.is_none(), picker(ui.ctx())) {
            let folder = Last::Folder.read(ui.ctx()).unwrap_or_default();
            let suggested = PathBuf::from(folder).join(&self.path);
            let picked = picker.save(suggested, self.format.label().to_owned(), self.format.extension().to_owned());
            self.browsing = Some(sw_panels::spawn(api, TASK, move |_caller| sw_panels::answered(picked)));
        }
    }

    /// What failed or is asked, and the buttons that go with it.
    fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>, state: Option<&RenderState>) {
        if let Some(failed) = &self.failed {
            notice(ui, Tone::Crit, failed.as_str());
        }
        if matches!(self.stage, Stage::Exists) {
            notice(ui, Tone::Warn, format!("{} is there already.", self.path));
            answers.button(ActionButton::new("Another name", "Leaves that file as it is"), Button::OtherFile);
            answers.button(ActionButton::new("Replace file", "Writes over that file").danger(), Button::Replace);
            return;
        }
        let looking = matches!(self.stage, Stage::Looking(_)).then(|| "The export starts".to_owned());
        let blocked = || self.size(state).err().or_else(|| whole(&self.path, Last::Folder.read(ui.ctx())).err());
        let why = NO_FILES.map(ToOwned::to_owned).or(looking).or_else(blocked);
        if let Some(why) = &why {
            hint(ui, why.as_str());
        }
        answers.button(ActionButton::new("Close", "Makes no picture"), Button::Close);
        let export = ActionButton::new("Export", "Writes the file; it appears once it is whole");
        answers.button(export.primary().disabled_because(why), Button::Export);
    }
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
    answers.button(cancel.disabled_because(sent), Button::Cancel);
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

/// All a file is written from.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web writes no files"))]
struct Content {
    path: PathBuf,
    pixels: Option<Pixels>,
    /// The shapes of an SVG; a PNG has none.
    drawing: Option<Box<Drawing>>,
    title: String,
    facts: Vec<PictureFact>,
    scale: f32,
}

/// A thread that writes a file.
struct Writing {
    permille: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    ended: Receiver<Result<(), ExportError>>,
}

#[cfg(target_arch = "wasm32")]
impl Writing {
    fn start(_content: Content) -> Result<Self, String> {
        Err(NO_FILES.unwrap_or_default().to_owned())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Writing {
    /// Starts to write `content`.
    fn start(content: Content) -> Result<Self, String> {
        let (permille, stop) = (Arc::new(AtomicU16::new(0)), Arc::new(AtomicBool::new(false)));
        let (sender, ended) = std::sync::mpsc::sync_channel(1);
        let (done, stopped) = (Arc::clone(&permille), Arc::clone(&stop));
        let thread = std::thread::Builder::new().name("sw-picture".to_owned());
        let started = thread.spawn(move || {
            let written = content.write(&done, &stopped);
            // A window that is gone has nobody to tell.
            drop(sender.send(written));
        });
        started.map_err(|error| error.to_string())?;
        Ok(Self { permille, stop, ended })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Content {
    fn write(&self, done: &AtomicU16, stop: &AtomicBool) -> Result<(), ExportError> {
        use eventfull_export_picture::{Progress, save_png, save_svg};
        use std::ops::ControlFlow;
        let pace = |progress: Progress| {
            if let Some(total) = progress.total.filter(|total| *total > 0) {
                let permille = progress.rows.min(total).saturating_mul(1000) / total;
                done.store(u16::try_from(permille).unwrap_or(1000), Ordering::Relaxed);
            }
            if stop.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        match (&self.drawing, &self.pixels) {
            (Some(drawing), pixels) => save_svg(&self.path, drawing, pixels.as_ref(), (&self.title, &self.facts), &pace),
            (None, Some(pixels)) => {
                let title = PictureFact { name: "Title".to_owned(), value: self.title.clone() };
                let facts: Vec<_> = std::iter::once(title).chain(self.facts.iter().cloned()).collect();
                save_png(&self.path, pixels, self.scale, &facts, &pace)
            }
            (None, None) => Err(ExportError::Write(std::io::Error::other("the picture is empty"))),
        }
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
        let request = PictureRequest {
            title: "Timeline".to_owned(),
            facts: Vec::new(),
            points: vec2(f32::NAN, 0.0),
        };
        let window = PictureWindow::new(request);
        assert_eq!(window.points, vec2(SIDE_MIN, SIDE_MIN));
        assert_eq!(window.path, "Timeline.png");
    }
}
