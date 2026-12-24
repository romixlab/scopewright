//! The export window itself: the choices, the start, and the job followed to its end.

use crate::model::{self, Loaded, Order, Started, TASK, taken};
use crate::saving::{Last, file_name, picker, with_extension};
use crate::{preview, settings};
use egui::{Context, ScrollArea, Ui};
use std::path::PathBuf;
use sw_api::sw_api_types::TimeRange;
use sw_api::sw_session_api::{
    EXPORT_CHANNELS_MAX, ExportFormatOwned, ExportPreviewOwned, ExportWhatOwned, JobId, JobInfoOwned, JobStateOwned,
};
use sw_api_types::ww_si::Millis;
use sw_api_types::ww_si::exact_units::Index;
use sw_items::export::ExportSettings;
use sw_panels::{Api, Failed, notice as notices};
use ve_basics::calls::im_promise::Promise;
use ve_theme::loading::ProgressRing;
use ve_theme::props::{PathField, PropertyRow, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Dialog, DialogOutcome, Tip, Tokens, Tone};
use ww_api::prelude::MaxLen;

/// Width of the window, in points.
const WIDTH: f32 = 640.0;
/// The share of the app's window the choices take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.7;
/// Most formats shown side by side; more are a list that opens.
const SEGMENTS_MAX: usize = 6;
/// Time between two looks at a running job.
const LOOK_EVERY: Millis<u64> = Millis::new(100);
/// Why the web build writes no file.
#[cfg(target_arch = "wasm32")]
const NO_FILES: Option<&str> = Some("A web page writes no files: Copy puts the table on the clipboard");
#[cfg(not(target_arch = "wasm32"))]
const NO_FILES: Option<&str> = None;

/// A span an export can take.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanChoice {
    /// What it is called: "Selection".
    pub label: &'static str,
    /// What it covers.
    pub about: String,
    /// The span, `None` for all there is; or why it cannot be taken now.
    pub span: Result<Option<TimeRange>, String>,
}

/// What a view offers to export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    /// What is exported; its span and its channels are the window's choice.
    pub what: ExportWhatOwned,
    /// The spans to choose from; the first that can be taken is chosen at first.
    pub spans: Vec<SpanChoice>,
    /// The names of the channels, in order; a choice where there are several.
    pub channels: Vec<String>,
}

/// What a button of the window answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Copy,
    Keep,
    Export,
    Replace,
    OtherFile,
    Background,
    Stop,
    Close,
}

/// How far the export is.
#[derive(Default)]
enum Stage {
    /// The person chooses.
    #[default]
    Choosing,
    /// The start was sent.
    Starting(Option<Promise<Started, Failed>>),
    /// A file is there already: the person says whether to write over it.
    Exists,
    /// The job writes the file.
    Running(Box<Running>),
}

/// A job followed to its end.
struct Running {
    job: JobId,
    /// The read of the job in flight.
    look: Option<Promise<JobInfoOwned, Failed>>,
    /// The egui time of the next read.
    next: f64,
    /// How much is written, 0 to 1.
    done: f32,
    /// The cancel sent.
    stopping: Option<Promise<(), Failed>>,
}

/// The export window of a view. It lives as long as the view keeps it; nothing of it is saved but the folder and the
/// format of the last export.
pub struct ExportWindow {
    request: ExportRequest,
    /// The span chosen, of the request's.
    span: usize,
    /// Which channels are written.
    channels: Vec<bool>,
    /// The formats and the settings under this export's.
    loaded: Option<Loaded>,
    loading: Option<Promise<Loaded, Failed>>,
    /// The id of the format chosen.
    format: String,
    /// The settings of this export.
    own: ExportSettings,
    keeping: Option<Promise<sw_api::sw_session_api::ExportDefaults, Failed>>,
    /// The order the preview shows or reads.
    asked: Option<Order>,
    previewing: Option<Promise<ExportPreviewOwned, Failed>>,
    preview: Option<Result<ExportPreviewOwned, Failed>>,
    /// Where the file goes; empty until the title is known or a person says.
    path: String,
    /// The path the system's dialog answered: it asked about a file already there itself.
    confirmed: Option<String>,
    browsing: Option<Promise<Option<PathBuf>, Failed>>,
    copying: Option<Promise<String, Failed>>,
    stage: Stage,
    /// Whether the job goes on without the window.
    background: bool,
    /// Why the last step failed.
    failed: Option<String>,
}

impl ExportWindow {
    /// The window that asks how `request` is exported.
    pub fn new(request: ExportRequest) -> Self {
        Self {
            span: request.spans.iter().position(|choice| choice.span.is_ok()).unwrap_or(0),
            channels: request.channels.iter().enumerate().map(|(at, _)| at < EXPORT_CHANNELS_MAX).collect(),
            request,
            loaded: None,
            loading: None,
            format: String::new(),
            own: ExportSettings::default(),
            keeping: None,
            asked: None,
            previewing: None,
            preview: None,
            path: String::new(),
            confirmed: None,
            browsing: None,
            copying: None,
            stage: Stage::Choosing,
            background: false,
            failed: None,
        }
    }

    /// Shows the window for this frame, or follows its job unseen once that goes on in the background. `false` once
    /// it is closed: the caller drops it then.
    pub fn show(&mut self, ctx: &Context, api: &Api) -> bool {
        if !self.poll(ctx, api) {
            return false;
        }
        if self.background {
            return true;
        }
        let title = match &self.preview {
            Some(Ok(preview)) => format!("Export {}", preview.title.as_str()),
            _ => "Export".to_owned(),
        };
        let height = ctx.content_rect().height() * HEIGHT_SHARE;
        let outcome = Dialog::new("sw_export_ui", title).width(WIDTH).show(ctx, |ui, answers| {
            if let Stage::Running(running) = &self.stage {
                running.ui(ui, answers);
                return;
            }
            // Without a least height it would keep that of the first frame, before the formats are read.
            ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| self.choices(ui, api));
            self.answers(ui, answers);
        });
        match outcome {
            None => true,
            Some(DialogOutcome::Answer(button)) => self.act(button, ctx, api),
            Some(DialogOutcome::Dismissed) => {
                self.background = matches!(self.stage, Stage::Running(_) | Stage::Starting(_));
                self.background
            }
        }
    }

    /// Does what `button` says; `false` when that closes the window.
    fn act(&mut self, button: Button, ctx: &Context, api: &Api) -> bool {
        match button {
            Button::Copy => {
                self.failed = None;
                self.copying = self.what().ok().map(|what| model::copy_with(api, what, self.own));
            }
            Button::Keep => {
                if let Some(loaded) = &self.loaded {
                    self.keep(api, self.own.over(loaded.defaults.project));
                    self.own = ExportSettings::default();
                }
            }
            Button::Export => self.start(ctx, api, self.confirmed.as_ref() == Some(&self.path)),
            Button::Replace => self.start(ctx, api, true),
            Button::OtherFile => self.stage = Stage::Choosing,
            Button::Background => self.background = true,
            Button::Stop => {
                if let Stage::Running(running) = &mut self.stage {
                    let job = running.job;
                    running.stopping = Some(sw_panels::spawn(api, TASK, move |caller| model::cancel(caller, job)));
                }
            }
            Button::Close => return false,
        }
        true
    }

    /// Takes the answers that came and sends the calls that are due; `false` once the job ended well.
    fn poll(&mut self, ctx: &Context, api: &Api) -> bool {
        self.load(ctx, api);
        self.preview_due(api);
        if let Some(copied) = taken(&mut self.copying) {
            match copied {
                Ok(text) => {
                    ctx.copy_text(text);
                    notices::raise(ctx, "Copied", "The table is on the clipboard; a spreadsheet pastes it as cells");
                }
                Err(error) => self.failed = Some(error.to_string()),
            }
        }
        if let Some(Ok(Some(path))) = taken(&mut self.browsing) {
            self.path = path.to_string_lossy().into_owned();
            self.confirmed = Some(self.path.clone());
        }
        let open = self.follow(ctx, api);
        let waits = self.loading.is_some() || self.previewing.is_some() || self.browsing.is_some() || self.copying.is_some();
        if waits || self.keeping.is_some() || matches!(self.stage, Stage::Starting(_)) {
            ctx.request_repaint();
        }
        open
    }

    /// Reads the formats and the settings once, and the settings again after the project's changed.
    fn load(&mut self, ctx: &Context, api: &Api) {
        if self.loaded.is_none() && self.loading.is_none() && self.failed.is_none() {
            self.loading = Some(sw_panels::spawn(api, TASK, model::load));
        }
        match taken(&mut self.loading) {
            Some(Ok(loaded)) => {
                let last = Last::Format.read(ctx);
                let known = loaded.formats.iter().find(|format| last.as_deref() == Some(format.id.as_str()));
                self.format = known.or(loaded.formats.first()).map(|format| format.id.as_str().to_owned()).unwrap_or_default();
                self.loaded = Some(loaded);
            }
            Some(Err(error)) => self.failed = Some(format!("The formats could not be read: {error}")),
            None => {}
        }
        match taken(&mut self.keeping) {
            Some(Ok(defaults)) => {
                if let Some(loaded) = &mut self.loaded {
                    loaded.defaults = defaults;
                }
                // The settings under the export's changed: the same order reads otherwise.
                self.asked = None;
            }
            Some(Err(error)) => self.failed = Some(format!("The project's settings were not changed: {error}")),
            None => {}
        }
    }

    /// Reads the preview of what is chosen, where that changed; an older read is dropped.
    fn preview_due(&mut self, api: &Api) {
        if let Some(read) = taken(&mut self.previewing) {
            self.preview = Some(read);
        }
        let Some(loaded) = &self.loaded else { return };
        let Ok(what) = self.what() else { return };
        let order = Order { what, format: self.format.clone(), settings: self.own };
        if self.keeping.is_none() && self.asked.as_ref() != Some(&order) {
            self.asked = Some(order.clone());
            self.previewing = Some(sw_panels::spawn(api, TASK, move |caller| model::preview(caller, order)));
        }
        if self.path.is_empty()
            && let Some(Ok(preview)) = &self.preview
            && let Some(format) = loaded.formats.iter().find(|format| format.id.as_str() == self.format)
        {
            self.path = format!("{}.{}", file_name(preview.title.as_str()), format.extension.as_str());
        }
    }

    /// Follows the start and the job; `false` once the file is written.
    fn follow(&mut self, ctx: &Context, api: &Api) -> bool {
        match &mut self.stage {
            Stage::Starting(start) => match taken(start) {
                Some(Ok(Started::Job(job))) => {
                    let running = Running { job, look: None, next: 0.0, done: 0.0, stopping: None };
                    self.stage = Stage::Running(Box::new(running));
                }
                Some(Ok(Started::Exists)) => (self.stage, self.background) = (Stage::Exists, false),
                Some(Err(error)) => self.back(format!("Nothing was exported: {error}")),
                None => {}
            },
            Stage::Running(running) => match running.follow(ctx, api) {
                Some(Ended::Written) => {
                    notices::raise(ctx, "Exported", format!("Written: {}", self.path));
                    return false;
                }
                Some(Ended::Stopped) => {
                    notices::raise(ctx, "Export cancelled", "No file was left behind");
                    return false;
                }
                Some(Ended::Lost(why)) => {
                    let why = format!("{why}. The file appears once it is whole: {}", self.path);
                    notices::raise(ctx, "Export goes on unseen", why);
                    return false;
                }
                Some(Ended::Failed(why)) => self.back(format!("The file was not written: {why}")),
                None => {}
            },
            Stage::Choosing | Stage::Exists => {}
        }
        true
    }

    /// Goes back to the choices, shown again, which say `why`.
    fn back(&mut self, why: String) {
        (self.stage, self.background) = (Stage::Choosing, false);
        self.failed = Some(why);
    }

    /// Starts the export, over a file already there when `replace` says so.
    fn start(&mut self, ctx: &Context, api: &Api, replace: bool) {
        let Ok(what) = self.what() else { return };
        self.failed = None;
        Last::Format.keep(ctx, self.format.clone());
        if let Some(folder) = self.confirmed.as_ref().and_then(|path| std::path::Path::new(path).parent()?.to_str()) {
            Last::Folder.keep(ctx, folder.to_owned());
        }
        let order = Order { what, format: self.format.clone(), settings: self.own };
        let to = (self.path.clone(), replace);
        self.stage = Stage::Starting(Some(sw_panels::spawn(api, TASK, move |caller| model::start(caller, order, to))));
    }

    /// Keeps `settings` as the project's.
    fn keep(&mut self, api: &Api, settings: ExportSettings) {
        self.failed = None;
        self.keeping = Some(sw_panels::spawn(api, TASK, move |caller| model::keep(caller, settings)));
    }

    /// What is exported, with the span and the channels chosen; why not, where a choice is missing.
    fn what(&self) -> Result<ExportWhatOwned, String> {
        let span = self.request.spans.get(self.span).map_or(Ok(None), |choice| choice.span.clone())?;
        let picked: Vec<_> = (0u16..).zip(&self.channels).filter(|(_, on)| **on).map(|(at, _)| Index::new(at)).collect();
        if picked.is_empty() && !self.channels.is_empty() {
            return Err("No channel is chosen".to_owned());
        }
        // Every channel is an empty list: a series past the limit of the list is written whole too.
        let picked = if picked.len() == self.channels.len() { Vec::new() } else { picked };
        let channels = MaxLen::new(picked).map_err(|_e| format!("One export takes {EXPORT_CHANNELS_MAX} channels at most, or all"))?;
        let mut what = self.request.what.clone();
        if let ExportWhatOwned::Spectrum(spectrum) = &mut what {
            (spectrum.span, spectrum.channels) = (span, channels);
        }
        Ok(what)
    }

    /// The choices, from what to where, with the preview between.
    fn choices(&mut self, ui: &mut Ui, api: &Api) {
        let space = Tokens::of_ui(ui).space;
        self.source_ui(ui);
        let Some(loaded) = &self.loaded else {
            hint(ui, "Reading the formats");
            return;
        };
        let before = self.format.clone();
        PropertyRow::new("Format")
            .tooltip("The kind of the file")
            .inline()
            .show(ui, |ui| format_ui(ui, &loaded.formats, &mut self.format));
        let find = |id: &str| loaded.formats.iter().find(|format| format.id.as_str() == id);
        let Some(format) = find(&self.format) else { return };
        if let Some(old) = find(&before).filter(|old| old.id != format.id) {
            self.path = with_extension(&self.path, (old.extension.as_str(), format.extension.as_str()));
            self.confirmed = None;
        }
        ui.add_space(space.s);
        let project = settings::rows(ui, &mut self.own, (&loaded.defaults, format));
        let (label, extension) = (format.label.as_str().to_owned(), format.extension.as_str().to_owned());
        ui.add_space(space.s);
        self.path_ui(ui, api, (label, extension));
        ui.add_space(space.s);
        match &self.preview {
            Some(Ok(preview)) => preview::show(ui, preview),
            Some(Err(error)) => {
                notice(ui, Tone::Crit, error.to_string());
            }
            None => {
                hint(ui, "Reading the first rows");
            }
        }
        if let Some(settings) = project {
            self.keep(api, settings);
        }
    }

    /// The span and the channels.
    fn source_ui(&mut self, ui: &mut Ui) {
        if !self.request.spans.is_empty() {
            PropertyRow::new("Span").tooltip("How much of it is exported").inline().show(ui, |ui| {
                let choices = self.request.spans.iter().enumerate();
                let spans = Segmented::new(&mut self.span).id_salt("sw_export_ui.span");
                let spans = choices.fold(spans, |spans, (at, choice)| {
                    spans.item_if(at, choice.label, choice.about.as_str(), choice.span.as_ref().err().cloned())
                });
                spans.show(ui);
            });
        }
        if self.channels.len() > 1 {
            PropertyRow::new("Channels").tooltip("The channels written, a column each").inline().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (on, name) in self.channels.iter_mut().zip(&self.request.channels) {
                        Tip::new(name.as_str()).text("Written as a column of its own").show(ui.checkbox(on, name.as_str()));
                    }
                });
            });
        }
    }

    /// Where the file goes: typed, or asked with the system's dialog.
    fn path_ui(&mut self, ui: &mut Ui, api: &Api, (label, extension): (String, String)) {
        let about = "Where the file goes. A path that does not start at a root is in the projects folder.";
        let field = PathField::new(&mut self.path)
            .label("File")
            .placeholder("A name, or a whole path")
            .tooltip(about)
            .browse("Ask with the system's dialog")
            .disabled_because(NO_FILES)
            .id_salt("sw_export_ui.path");
        let shown = field.show(ui);
        if let (true, Some(picker)) = (shown.browse && self.browsing.is_none(), picker(ui.ctx())) {
            let folder = Last::Folder.read(ui.ctx()).unwrap_or_default();
            // A path typed whole goes before the last folder.
            let suggested = PathBuf::from(folder).join(&self.path);
            let picked = picker.save(suggested, label, extension);
            self.browsing = Some(sw_panels::spawn(api, TASK, move |_caller| sw_panels::answered(picked)));
        }
    }

    /// What failed or is asked, and the buttons that go with it.
    fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        if let Some(failed) = &self.failed {
            notice(ui, Tone::Crit, failed.as_str());
        }
        if matches!(self.stage, Stage::Exists) {
            notice(ui, Tone::Warn, format!("{} is there already.", self.path));
            answers.button(ActionButton::new("Another name", "Leaves that file as it is"), Button::OtherFile);
            answers.button(ActionButton::new("Replace file", "Writes over that file").danger(), Button::Replace);
            return;
        }
        let blocked = self.blocked();
        let same = (self.own == ExportSettings::default()).then_some("No setting of this export differs");
        answers.button(ActionButton::new("Close", "Exports nothing"), Button::Close);
        let keep = ActionButton::new("Keep for project", "Every export of this project takes these settings from now on");
        answers.button(keep.disabled_because(same), Button::Keep);
        let copy = ActionButton::new("Copy", "Puts the table on the clipboard; a spreadsheet pastes it as cells");
        answers.button(copy.disabled_because(blocked.clone()), Button::Copy);
        let no_path = self.path.trim().is_empty().then(|| "Say where the file goes".to_owned());
        let why = NO_FILES.map(ToOwned::to_owned).or(blocked).or(no_path);
        let export = ActionButton::new("Export", "Writes the file; it appears once it is whole");
        answers.button(export.primary().disabled_because(why), Button::Export);
    }

    /// Why nothing can be exported as chosen.
    fn blocked(&self) -> Option<String> {
        if matches!(self.stage, Stage::Starting(_)) {
            return Some("The export starts".to_owned());
        }
        if self.loaded.is_none() {
            return Some("The formats are not read yet".to_owned());
        }
        match (self.what(), &self.preview) {
            (Err(why), _) => Some(why),
            (Ok(_), Some(Err(error))) if self.previewing.is_none() => Some(error.to_string()),
            _ => None,
        }
    }
}

/// The formats, `picked` the id of the one chosen: side by side, or a list once they are many.
fn format_ui(ui: &mut Ui, formats: &[ExportFormatOwned], picked: &mut String) {
    if formats.len() <= SEGMENTS_MAX {
        let choice = Segmented::new(picked).id_salt("sw_export_ui.format");
        let choice = formats.iter().fold(choice, |choice, format| {
            choice.item(format.id.as_str().to_owned(), format.label.as_str(), format.about.as_str())
        });
        choice.show(ui);
        return;
    }
    let label = formats
        .iter()
        .find(|format| format.id.as_str() == picked)
        .map_or("", |format| format.label.as_str());
    egui::ComboBox::from_id_salt("sw_export_ui.format")
        .selected_text(label.to_owned())
        .show_ui(ui, |ui| {
            for format in formats {
                let option = ui.selectable_value(picked, format.id.as_str().to_owned(), format.label.as_str());
                Tip::new(format.label.as_str()).text(format.about.as_str()).show(option);
            }
        });
}

/// How a job ended.
enum Ended {
    Written,
    Stopped,
    Failed(String),
    /// The job could not be read, as when the window turned to another project: it goes on unseen.
    Lost(String),
}

impl Running {
    /// Reads the job when that is due; how it ended, once it did.
    fn follow(&mut self, ctx: &Context, api: &Api) -> Option<Ended> {
        let now = ctx.input(|input| input.time);
        let every = std::time::Duration::from(LOOK_EVERY);
        ctx.request_repaint_after(every);
        // A refused cancel: the job goes on, and its button is on again.
        drop(taken(&mut self.stopping));
        let read = taken(&mut self.look);
        if read.is_none() && self.look.is_none() && now >= self.next {
            let job = self.job;
            self.next = now + every.as_secs_f64();
            self.look = Some(sw_panels::spawn(api, TASK, move |caller| model::job(caller, job)));
        }
        match read? {
            Ok(info) => {
                self.done = f32::from(info.done.get()) / 1000.0;
                match info.state {
                    JobStateOwned::Running => None,
                    JobStateOwned::Done => Some(Ended::Written),
                    JobStateOwned::Cancelled => Some(Ended::Stopped),
                    JobStateOwned::Failed { error } => Some(Ended::Failed(error.as_str().to_owned())),
                    JobStateOwned::Unknown(_) => Some(Ended::Failed("the job ended in a state this app does not know".to_owned())),
                }
            }
            Err(error) => Some(Ended::Lost(error.to_string())),
        }
    }

    /// Its progress, and what can be done while it runs.
    fn ui(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        ui.horizontal(|ui| {
            ui.add(ProgressRing::new(self.done).waiting_for("The file being written"));
            ui.label("Writing the file; it appears once it is whole.");
        });
        let sent = self.stopping.is_some().then_some("The cancel is sent");
        answers.button(
            ActionButton::new("Cancel export", "Stops it and leaves no file").disabled_because(sent),
            Button::Stop,
        );
        answers.button(
            ActionButton::new("In background", "Closes this window; a notice tells when it is done"),
            Button::Background,
        );
    }
}
