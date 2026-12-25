//! The export window itself: the choices, the start, and the job followed to its end.

use crate::layers::{self, Below, Groups};
use crate::model::{self, Agreed, Loaded, Order, Started, TASK, taken};
use crate::running::{Ended, Running};
use crate::saving::{Last, file_name, picker, with_extension};
use crate::settings::{self, Drafts, Given};
use crate::{kinds, preview};
use egui::{Context, ScrollArea, Ui};
use std::path::PathBuf;
use sw_api::sw_api_types::TimeRange;
use sw_api::sw_session_api::{EXPORT_CHANNELS_MAX, ExportPreviewOwned, ExportTargetOwned, ExportWhatOwned};
use sw_api_types::ww_si::{exact_units::Index, units::Channel};
use sw_panels::{Api, Failed, notice as notices};
use ve_basics::calls::im_promise::Promise;
use ve_theme::props::{PathField, PropertyRow, Segmented, hint, notice};
use ve_theme::{ActionButton, Answers, Dialog, DialogOutcome, Tip, Tokens, Tone};
use ww_api::prelude::MaxLen;

/// Width of the window, in points.
const WIDTH: f32 = 640.0;
/// The share of the app's window the choices take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.7;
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
    /// What can be exported, a kind each, all of the same tracks; the first with a format that takes it is chosen at
    /// first. The span and the channels are the window's choice.
    pub whats: Vec<ExportWhatOwned>,
    /// The spans to choose from; the first that can be taken is chosen at first.
    pub spans: Vec<SpanChoice>,
    /// The names of the channels, in order; a choice where there are several.
    pub channels: Vec<String>,
}

/// What a button of the window answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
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
    /// These files would be written: the person says whether to.
    Asks(Vec<ExportTargetOwned>),
    /// The job writes the file.
    Running(Box<Running>),
}

/// The export window of a view. It lives as long as the view keeps it; nothing of it is saved but the folder and the
/// format of the last export.
pub struct ExportWindow {
    request: ExportRequest,
    /// Which of the request's kinds is exported.
    kind: usize,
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
    own: Groups,
    /// What is written into the settings, between frames.
    drafts: Drafts,
    keeping: Option<Promise<Below, Failed>>,
    /// The order the preview shows or reads.
    asked: Option<Order>,
    previewing: Option<Promise<ExportPreviewOwned, Failed>>,
    preview: Option<Result<ExportPreviewOwned, Failed>>,
    /// Where the file goes; empty until the title is known or a person says.
    path: String,
    /// The path the window filled in itself: another kind gets another name.
    suggested: String,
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
            kind: 0,
            loaded: None,
            loading: None,
            format: String::new(),
            own: Groups::new(),
            drafts: Drafts::new(),
            keeping: None,
            asked: None,
            previewing: None,
            preview: None,
            path: String::new(),
            suggested: String::new(),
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
                self.copying = self.what().ok().map(|what| model::copy_with(api, what, layers::text(&self.own)));
            }
            Button::Keep => self.keep_own(api),
            Button::Export => self.start(ctx, api, self.agreed()),
            Button::Replace => {
                if let Stage::Asks(files) = std::mem::take(&mut self.stage) {
                    self.start(ctx, api, Agreed::Files(files));
                }
            }
            Button::OtherFile => self.stage = Stage::Choosing,
            Button::Background => self.background = true,
            Button::Stop => {
                if let Stage::Running(running) = &mut self.stage {
                    running.stop(api);
                }
            }
            Button::Close => return false,
        }
        true
    }

    /// What the person agreed to before the export starts: the path, where they chose it in the system's dialog.
    fn agreed(&self) -> Agreed {
        if self.confirmed.as_ref() == Some(&self.path) {
            Agreed::Path
        } else {
            Agreed::Nothing
        }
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
            let track = self.request.whats.first().and_then(|what| what.tracks().first()).map(|track| track.track);
            self.loading = Some(sw_panels::spawn(api, TASK, move |caller| model::load(caller, track)));
        }
        match taken(&mut self.loading) {
            Some(Ok(loaded)) => {
                let can = |what: &ExportWhatOwned| kinds::off(&loaded.offers, what.kind()).is_none();
                self.kind = self.request.whats.iter().position(can).unwrap_or(0);
                self.format = Last::Format.read(ctx).unwrap_or_default();
                self.loaded = Some(loaded);
                self.fit_format();
            }
            Some(Err(error)) => self.failed = Some(format!("The formats could not be read: {error}")),
            None => {}
        }
        match taken(&mut self.keeping) {
            Some(Ok(below)) => {
                if let Some(loaded) = &mut self.loaded {
                    loaded.below = below;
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
        let order = Order {
            what,
            format: self.format.clone(),
            settings: layers::text(&self.own),
        };
        if self.keeping.is_none() && self.asked.as_ref() != Some(&order) {
            self.asked = Some(order.clone());
            self.previewing = Some(sw_panels::spawn(api, TASK, move |caller| model::preview(caller, order)));
        }
        if self.path.is_empty()
            && let Some(Ok(preview)) = &self.preview
            && let Some(format) = loaded.formats.iter().find(|format| format.id.as_str() == self.format)
        {
            self.path = format!("{}.{}", file_name(preview.title.as_str()), format.extension.as_str());
            self.suggested.clone_from(&self.path);
        }
    }

    /// Follows the start and the job; `false` once the file is written.
    fn follow(&mut self, ctx: &Context, api: &Api) -> bool {
        match &mut self.stage {
            Stage::Starting(start) => match taken(start) {
                Some(Ok(Started::Job(job))) => {
                    self.stage = Stage::Running(Box::new(Running::new(job)));
                }
                Some(Ok(Started::Asks(files))) => (self.stage, self.background) = (Stage::Asks(files), false),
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
            Stage::Choosing | Stage::Asks(_) => {}
        }
        true
    }

    /// Goes back to the choices, shown again, which say `why`.
    fn back(&mut self, why: String) {
        (self.stage, self.background) = (Stage::Choosing, false);
        self.failed = Some(why);
    }

    /// Starts the export, as far as the person `agreed` to its files.
    fn start(&mut self, ctx: &Context, api: &Api, agreed: Agreed) {
        let Ok(what) = self.what() else { return };
        self.failed = None;
        Last::Format.keep(ctx, self.format.clone());
        if let Some(folder) = self.confirmed.as_ref().and_then(|path| std::path::Path::new(path).parent()?.to_str()) {
            Last::Folder.keep(ctx, folder.to_owned());
        }
        let order = Order {
            what,
            format: self.format.clone(),
            settings: layers::text(&self.own),
        };
        let to = (self.path.clone(), agreed);
        self.stage = Stage::Starting(Some(sw_panels::spawn(api, TASK, move |caller| model::start(caller, order, to))));
    }

    /// Keeps the settings of this export as the project's.
    fn keep_own(&mut self, api: &Api) {
        if let Some(loaded) = &self.loaded {
            let settings = settings::kept(&self.own, &loaded.below, &loaded.groups);
            self.keep(api, &settings);
            self.own = Groups::new();
        }
    }

    /// Keeps `settings` as the project's.
    fn keep(&mut self, api: &Api, settings: &Groups) {
        self.failed = None;
        let settings = layers::text(settings);
        self.keeping = Some(sw_panels::spawn(api, TASK, move |caller| model::keep(caller, settings)));
    }

    /// Chooses a format that takes the kind chosen, where the one chosen does not.
    fn fit_format(&mut self) {
        let Some(loaded) = &self.loaded else { return };
        let kind = self.request.whats.get(self.kind).and_then(ExportWhatOwned::kind);
        self.format = kinds::fitting(&loaded.offers, kind, &self.format);
    }

    /// Turns to the kind just chosen: its own format, preview and file name.
    fn kind_changed(&mut self) {
        self.fit_format();
        (self.asked, self.previewing, self.preview) = (None, None, None);
        if self.path == self.suggested {
            self.path.clear();
        }
    }

    /// The channels chosen; why not, where none is or too many are.
    fn picked(&self) -> Result<MaxLen<Vec<Index<Channel, u16>>, EXPORT_CHANNELS_MAX>, String> {
        let picked: Vec<_> = (0u16..).zip(&self.channels).filter(|(_, on)| **on).map(|(at, _)| Index::new(at)).collect();
        if picked.is_empty() && !self.channels.is_empty() {
            return Err("No channel is chosen".to_owned());
        }
        // Every channel is an empty list: a series past the limit of the list is written whole too.
        let picked = if picked.len() == self.channels.len() { Vec::new() } else { picked };
        MaxLen::new(picked).map_err(|_e| format!("One export takes {EXPORT_CHANNELS_MAX} channels at most, or all"))
    }

    /// What is exported, with the span and the channels chosen; why not, where a choice is missing.
    fn what(&self) -> Result<ExportWhatOwned, String> {
        let what = self.request.whats.get(self.kind).cloned().ok_or_else(|| "Nothing is exported".to_owned())?;
        if let Some(loaded) = &self.loaded
            && let Some(why) = kinds::format_off(&loaded.offers, what.kind(), &self.format)
        {
            return Err(why);
        }
        let span = self.request.spans.get(self.span).map_or(Ok(None), |choice| choice.span.clone())?;
        self.within(what, span)
    }

    /// `what` over `span`, with the channels chosen where it has channels.
    fn within(&self, mut what: ExportWhatOwned, span: Option<TimeRange>) -> Result<ExportWhatOwned, String> {
        match &mut what {
            ExportWhatOwned::Spectrum(of) => (of.span, of.channels) = (span, self.picked()?),
            ExportWhatOwned::Series(of) => (of.span, of.channels) = (span, self.picked()?),
            ExportWhatOwned::Items(of) => of.span = span,
            ExportWhatOwned::Frames(of) => of.span = span,
            ExportWhatOwned::Levels(of) => of.span = span,
            ExportWhatOwned::Unknown(_) => {}
        }
        Ok(what)
    }

    /// The choices, from what to where, with the preview between.
    fn choices(&mut self, ui: &mut Ui, api: &Api) {
        let space = Tokens::of_ui(ui).space;
        self.kind_ui(ui);
        self.source_ui(ui);
        let Some(loaded) = &self.loaded else {
            hint(ui, "Reading the formats");
            return;
        };
        let before = self.format.clone();
        let kind = self.request.whats.get(self.kind).and_then(ExportWhatOwned::kind);
        PropertyRow::new("Format")
            .tooltip("The kind of the file")
            .inline()
            .show(ui, |ui| kinds::format_ui(ui, &kinds::formats(loaded, kind), &mut self.format));
        let find = |id: &str| loaded.formats.iter().find(|format| format.id.as_str() == id);
        let Some(format) = find(&self.format) else { return };
        if let Some(old) = find(&before).filter(|old| old.id != format.id) {
            let extensions = (old.extension.as_str(), format.extension.as_str());
            self.path = with_extension(&self.path, extensions);
            self.suggested = with_extension(&self.suggested, extensions);
            self.confirmed = None;
        }
        ui.add_space(space.s);
        let told = self.preview.as_ref().and_then(|preview| preview.as_ref().ok());
        let given = Given { groups: &loaded.groups, below: &loaded.below, format, told };
        let project = settings::rows(ui, (&mut self.own, &mut self.drafts), given);
        let (label, extension) = (format.says_label.as_str().to_owned(), format.extension.as_str().to_owned());
        ui.add_space(space.s);
        self.path_ui(ui, api, (label, extension));
        ui.add_space(space.s);
        let Some(loaded) = &self.loaded else { return };
        let Some(format) = loaded.formats.iter().find(|format| format.id.as_str() == self.format) else {
            return;
        };
        match &self.preview {
            Some(Ok(preview)) => preview::show(ui, preview, (&loaded.groups, format)),
            Some(Err(error)) => {
                notice(ui, Tone::Crit, error.to_string());
            }
            None => {
                hint(ui, "Reading the first rows");
            }
        }
        if let Some(settings) = project {
            self.keep(api, &settings);
        }
    }

    /// The kind, where there are several.
    fn kind_ui(&mut self, ui: &mut Ui) {
        let Some(loaded) = self.loaded.as_ref().filter(|_| self.request.whats.len() > 1) else {
            return;
        };
        let before = self.kind;
        PropertyRow::new("Export").tooltip("What of the track is exported").inline().show(ui, |ui| {
            kinds::kind_ui(ui, (&self.request.whats, &loaded.offers), &mut self.kind);
        });
        if self.kind != before {
            self.kind_changed();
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
        let by_channel = matches!(self.request.whats.get(self.kind), Some(ExportWhatOwned::Spectrum(_) | ExportWhatOwned::Series(_)));
        if by_channel && self.channels.len() > 1 {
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
        if let Stage::Asks(files) = &self.stage {
            ask(ui, answers, files);
            return;
        }
        let blocked = self.blocked();
        let same = self.own.is_empty().then_some("No setting of this export differs");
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
            (Ok(_), Some(Ok(preview))) if self.previewing.is_none() => {
                preview.says_refused.as_ref().map(|unfit| unfit.reason.as_str().to_owned())
            }
            _ => None,
        }
    }
}

/// Asks whether to write `files`, each named, with those that are there already.
fn ask(ui: &mut Ui, answers: &mut Answers<Button>, files: &[ExportTargetOwned]) {
    let there = files.iter().filter(|file| file.exists).count();
    let name = |file: &ExportTargetOwned| {
        let path = file.path.0.as_str();
        match (files.len(), file.exists) {
            (0 | 1, true) => format!("{path} is there already."),
            (_, true) => format!("{path} (there already)"),
            (_, false) => path.to_owned(),
        }
    };
    let names: Vec<String> = files.iter().map(name).collect();
    let names = names.join("\n");
    let shown = if files.len() > 1 {
        format!("This export writes {} files:\n{names}", files.len())
    } else {
        names
    };
    notice(ui, Tone::Warn, shown);
    answers.button(ActionButton::new("Another name", "Writes nothing, and changes no file"), Button::OtherFile);
    let write = match (files.len(), there) {
        (0 | 1, 0) => ActionButton::new("Write file", "Writes this file").primary(),
        (several, 0) => ActionButton::new(format!("Write {several} files"), "Writes all of them, over none").primary(),
        (0 | 1, _) => ActionButton::new("Replace file", "Writes over that file").danger(),
        (several, _) => {
            ActionButton::new(format!("Write {several}, replace {there}"), "Writes all of them, over those there already").danger()
        }
    };
    answers.button(write, Button::Replace);
}
