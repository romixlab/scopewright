//! The export window itself: what is exported, its span, and then the choices of data, of a picture or of a video.

use crate::button::Button;
use crate::data::{DataPart, Of};
use crate::film::{self, Asked, FilmPart};
use crate::kinds::{self, Kind};
use crate::picture::{DrawsPicture, PicturePart, Shown};
use crate::request::{ExportRequest, ExportSource, First};
use crate::span::SpanPick;
use egui::{Context, ScrollArea, Ui};
use egui_wgpu::RenderState;
use sw_api::sw_exports_api::ExportKind;
use sw_panels::Api;
use ve_theme::props::{PropertyRow, Segmented, hint, notice};
use ve_theme::{Answers, Dialog, DialogOutcome, Tokens, Tone};

/// Width of the window, in points.
const WIDTH: f32 = 680.0;
/// The share of the app's window the choices take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.7;

/// The window goes with its view to an OS window on another thread.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<ExportWindow>();
};

/// The export window of a view. It lives as long as the view keeps it; nothing of it is saved but the folder of the last
/// export and the format last chosen for each sort of track.
pub(crate) struct ExportWindow {
    request: ExportRequest,
    /// Which of the request's sources is exported.
    source: usize,
    /// What is exported; `None` until the formats say what the track is.
    kind: Option<Kind>,
    /// The kind the data part has turned to.
    turned: Option<ExportKind>,
    span: SpanPick,
    data: DataPart,
    picture: PicturePart,
    film: FilmPart,
}

impl ExportWindow {
    /// The window that asks how `request` is exported; `None` for a request without a source.
    pub(crate) fn new(request: ExportRequest) -> Option<Self> {
        let source = request.sources.first()?;
        let (kind, wanted) = match &request.first {
            _ if request.no_data.is_some() => (Some(Kind::Picture), None),
            First::Track => (None, None),
            First::Format(format) => (None, Some(format.clone())),
            First::Kind(kind) => (Some(Kind::Data(*kind)), None),
            First::Picture => (Some(Kind::Picture), None),
        };
        Some(Self {
            source: 0,
            kind,
            turned: None,
            span: SpanPick::new(&request.spans),
            data: DataPart::new(source, wanted),
            picture: PicturePart::new(&request.picture),
            film: FilmPart::new(&request),
            request,
        })
    }

    /// Shows the window for this frame; `false` once it is closed: the caller drops it then.
    ///
    /// `state` is the window's own render state, `None` where it draws without wgpu; `view` draws the pictures.
    pub(crate) fn show(&mut self, ctx: &Context, (api, state): (&Api, Option<&RenderState>), view: &mut dyn DrawsPicture) -> bool {
        if !self.poll(ctx, (api, state), view) {
            return false;
        }
        if self.data.in_background() || self.film.in_background() {
            return true;
        }
        let height = ctx.content_rect().height() * HEIGHT_SHARE;
        let dialog = Dialog::new("sw_export_ui", self.title()).width(WIDTH);
        let outcome = dialog.show(ctx, |ui, answers| self.body(ui, answers, (api, state), height));
        match outcome {
            None => true,
            Some(DialogOutcome::Answer(button)) => self.act(button, ctx, (api, state), view),
            Some(DialogOutcome::Dismissed) => self.dismissed(),
        }
    }

    /// The job that runs, else the choices in at most `height` points and the buttons.
    fn body(&mut self, ui: &mut Ui, answers: &mut Answers<Button>, (api, state): (&Api, Option<&RenderState>), height: f32) {
        if let Some(running) = self.data.running() {
            running.ui(ui, answers);
            return;
        }
        if self.picture.is_working() {
            self.picture.working(ui, answers);
            return;
        }
        if self.film.is_working() {
            self.film.working(ui, answers);
            return;
        }
        // Without a least height it would keep that of the first frame, before the formats are read.
        ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .show(ui, |ui| self.choices(ui, api));
        self.answers(ui, answers, state);
    }

    /// The window was closed: a job goes on without it; `false` when nothing does.
    fn dismissed(&mut self) -> bool {
        if self.picture.is_working() {
            return self.picture.stop();
        }
        self.film.dismissed() || self.data.dismissed()
    }

    fn title(&self) -> String {
        let of = match self.kind {
            Some(Kind::Picture) => self.picture.title(&self.request.picture),
            Some(Kind::Film) => film::title(&self.request),
            _ => self.data.title(),
        };
        of.map_or_else(|| "Export".to_owned(), |of| format!("Export {of}"))
    }

    fn act(&mut self, button: Button, ctx: &Context, (api, state): (&Api, Option<&RenderState>), view: &mut dyn DrawsPicture) -> bool {
        let Some(source) = self.request.sources.get(self.source) else {
            return false;
        };
        if self.kind == Some(Kind::Picture) {
            let shown = shown(&self.request, (source, &self.span), &self.picture);
            return self.picture.act(button, (ctx, api, state), &shown, view);
        }
        if self.kind == Some(Kind::Film) {
            let asked = Asked::of(&self.request, (source, &self.span));
            return self.film.act(button, api, &asked);
        }
        let of = of((self.kind, &self.span), &self.request, source);
        self.data.act(button, (ctx, api), &of)
    }

    /// Takes the answers that came and sends the calls that are due; `false` once the file is written.
    fn poll(&mut self, ctx: &Context, (api, state): (&Api, Option<&RenderState>), view: &mut dyn DrawsPicture) -> bool {
        let Some(source) = self.request.sources.get(self.source) else {
            return false;
        };
        if self.kind.is_none()
            && let Some(offers) = self.data.offers()
        {
            self.kind = Some(match &self.request.first {
                First::Format(format) => kinds::of_format(offers, format),
                First::Track | First::Kind(_) | First::Picture => kinds::of_track(offers),
            });
        }
        if self.data.offers().is_some()
            && let Some(Kind::Data(kind)) = self.kind
            && self.turned != Some(kind)
        {
            self.turned = Some(kind);
            self.data.turn_to(ctx, (source, kind));
        }
        let of = of((self.kind, &self.span), &self.request, source);
        if self.request.no_data.is_none() && !self.data.poll((ctx, api), &of) {
            return false;
        }
        self.poll_view(ctx, (api, state), view)
    }

    /// Goes on with the picture or the video, whichever is chosen: the view draws one of them at a time.
    fn poll_view(&mut self, ctx: &Context, (api, state): (&Api, Option<&RenderState>), view: &mut dyn DrawsPicture) -> bool {
        let Some(source) = self.request.sources.get(self.source) else {
            return false;
        };
        if self.kind != Some(Kind::Picture) {
            self.picture.rest();
        }
        if self.kind != Some(Kind::Film) {
            self.film.rest();
        }
        match self.kind {
            Some(Kind::Picture) => {
                let shown = shown(&self.request, (source, &self.span), &self.picture);
                self.picture.poll(ctx, state, &shown, view)
            }
            Some(Kind::Film) => {
                let asked = Asked::of(&self.request, (source, &self.span));
                self.film.poll(ctx, (api, state), &asked, view)
            }
            Some(Kind::Data(_)) | None => true,
        }
    }

    /// What is exported, where that is known.
    fn kind_ui(&mut self, ui: &mut Ui) {
        let Some(mut kind) = self.kind else { return };
        let offers = self.data.offers();
        let off = |kind: Kind| match (kind, offers) {
            (Kind::Picture, _) => None,
            (Kind::Film, _) => film::off(&self.request).map(str::to_owned),
            _ if self.request.no_data.is_some() => self.request.no_data.clone(),
            (Kind::Data(kind), Some(offers)) => kinds::off(offers, Some(kind)),
            (Kind::Data(_), None) => Some("The formats are not read yet".to_owned()),
        };
        let is_table = self.request.sources.get(self.source).is_some_and(|source| source.table_path().is_some());
        PropertyRow::new("What").tooltip("What of the view goes into the file").inline().show(ui, |ui| {
            kinds::kind_ui(ui, is_table, &off, &mut kind);
        });
        self.kind = Some(kind);
    }

    /// The span and the choices of the video.
    fn film_choices(&mut self, ui: &mut Ui) {
        let Some(source) = self.request.sources.get(self.source) else {
            return;
        };
        self.span.ui(ui, (source, &self.request.spans), (None, film::extent(&self.request)));
        let asked = Asked::of(&self.request, (source, &self.span));
        self.film.choices(ui, &asked);
    }

    /// The choices: what, over which span, and those of the data, of the picture or of the video.
    fn choices(&mut self, ui: &mut Ui, api: &Api) {
        self.kind_ui(ui);
        if self.kind == Some(Kind::Film) {
            self.film_choices(ui);
            return;
        }
        let no_span = self.picture.no_span(&self.request.picture);
        // a picture of the view as it stands is of no one track
        if self.kind != Some(Kind::Picture) || no_span.is_none() {
            self.source_ui(ui);
        }
        let Some(source) = self.request.sources.get(self.source) else {
            return;
        };
        if self.kind == Some(Kind::Picture) {
            self.picture.view_ui(ui, &self.request.picture);
            let extent = self.picture.extent(&self.request.picture);
            self.span.ui(ui, (source, &self.request.spans), (no_span, extent));
            let shown = shown(&self.request, (source, &self.span), &self.picture);
            self.picture.choices(ui, api, &shown);
            return;
        }
        self.span.ui(ui, (source, &self.request.spans), (None, None));
        ui.add_space(Tokens::of_ui(ui).space.s);
        let of = of((self.kind, &self.span), &self.request, source);
        self.data.choices(ui, api, &of);
    }

    /// The track, where the view is of several.
    fn source_ui(&mut self, ui: &mut Ui) {
        if self.request.sources.len() < 2 {
            return;
        }
        let before = self.source;
        PropertyRow::new("Track").tooltip("The track whose data is written").inline().show(ui, |ui| {
            let choice = Segmented::new(&mut self.source).id_salt("sw_export_ui.source");
            let sources = self.request.sources.iter().enumerate();
            let choice = sources.fold(choice, |choice, (at, source)| choice.item(at, source.name.as_str(), "The data of this track"));
            choice.show(ui);
        });
        if self.source != before
            && let Some(source) = self.request.sources.get(self.source)
        {
            self.data = DataPart::new(source, None);
            self.turned = None;
            self.span.source_changed();
        }
    }

    /// What failed, and the buttons.
    fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>, state: Option<&RenderState>) {
        let Some(source) = self.request.sources.get(self.source) else {
            return;
        };
        let failed = match self.kind {
            Some(Kind::Picture) => self.picture.failed(),
            Some(Kind::Film) => self.film.failed(),
            Some(Kind::Data(_)) | None => self.data.failed(),
        };
        if let Some(failed) = failed {
            notice(ui, Tone::Crit, failed);
        }
        if self.kind == Some(Kind::Picture) {
            let shown = shown(&self.request, (source, &self.span), &self.picture);
            self.picture.answers(ui, answers, (&shown, state));
            return;
        }
        if self.kind == Some(Kind::Film) {
            let asked = Asked::of(&self.request, (source, &self.span));
            self.film.answers(ui, answers, &asked);
            return;
        }
        if self.kind.is_none() && failed.is_none() {
            hint(
                ui,
                if source.table_path().is_some() {
                    "Reading what the table holds"
                } else {
                    "Reading what the track holds"
                },
            );
        }
        let of = of((self.kind, &self.span), &self.request, source);
        self.data.answers(ui, answers, &of);
    }
}

/// The data chosen of `source`.
fn of<'a>((kind, span): (Option<Kind>, &SpanPick), request: &ExportRequest, source: &'a ExportSource) -> Of<'a> {
    Of {
        source,
        kind: match kind {
            Some(Kind::Data(kind)) => Some(kind),
            Some(Kind::Picture | Kind::Film) | None => None,
        },
        span: span.span(source, &request.spans),
    }
}

/// The picture chosen.
fn shown<'a>(request: &'a ExportRequest, (source, span): (&ExportSource, &SpanPick), picture: &PicturePart) -> Shown<'a> {
    let span = match (picture.no_span(&request.picture), picture.extent(&request.picture)) {
        (Some(_), _) => Ok(None),
        (None, Some(extent)) => span.within(extent, source, &request.spans).map(Some),
        (None, None) => span.whole(source, &request.spans).map(Some),
    };
    Shown { views: &request.picture, span }
}
