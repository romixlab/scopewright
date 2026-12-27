//! The export window itself: what is exported, its span, and then the choices of data or of a picture.

use crate::data::{DataPart, Of};
use crate::kinds::{self, Kind};
use crate::picture::{DrawsPicture, PicturePart, Shown};
use crate::request::{ExportRequest, ExportSource, First};
use crate::span::SpanPick;
use egui::{Context, ScrollArea, Ui};
use egui_wgpu::RenderState;
use sw_api::sw_session_api::ExportKind;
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
}

impl ExportWindow {
    /// The window that asks how `request` is exported; `None` for a request without a source.
    pub(crate) fn new(request: ExportRequest) -> Option<Self> {
        let source = request.sources.first()?;
        let kind = match request.first {
            _ if request.no_data.is_some() => Some(Kind::Picture),
            First::Track => None,
            First::Kind(kind) => Some(Kind::Data(kind)),
            First::Picture => Some(Kind::Picture),
        };
        Some(Self {
            source: 0,
            kind,
            turned: None,
            span: SpanPick::new(&request.spans),
            data: DataPart::new(source),
            picture: PicturePart::new(&request.picture),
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
        if self.data.in_background() {
            return true;
        }
        let height = ctx.content_rect().height() * HEIGHT_SHARE;
        let outcome = Dialog::new("sw_export_ui", self.title()).width(WIDTH).show(ctx, |ui, answers| {
            if let Some(running) = self.data.running() {
                running.ui(ui, answers);
                return;
            }
            if self.picture.is_working() {
                self.picture.working(ui, answers);
                return;
            }
            // Without a least height it would keep that of the first frame, before the formats are read.
            ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| self.choices(ui, api));
            self.answers(ui, answers, state);
        });
        match outcome {
            None => true,
            Some(DialogOutcome::Answer(button)) => self.act(button, ctx, (api, state), view),
            Some(DialogOutcome::Dismissed) if self.picture.is_working() => self.picture.stop(),
            Some(DialogOutcome::Dismissed) => self.data.dismissed(),
        }
    }

    fn title(&self) -> String {
        let of = match self.kind {
            Some(Kind::Picture) => self.picture.title(&self.request.picture),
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
            self.kind = Some(kinds::of_track(offers));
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
        if self.kind != Some(Kind::Picture) {
            self.picture.rest();
            return true;
        }
        let shown = shown(&self.request, (source, &self.span), &self.picture);
        self.picture.poll(ctx, state, &shown, view)
    }

    /// The choices: what, over which span, and those of the data or of the picture.
    fn choices(&mut self, ui: &mut Ui, api: &Api) {
        if let Some(mut kind) = self.kind {
            let offers = self.data.offers();
            let off = |kind: Kind| match (kind, offers) {
                (Kind::Picture, _) => None,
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
            self.data = DataPart::new(source);
            self.turned = None;
            self.span.source_changed();
        }
    }

    /// What failed, and the buttons.
    fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>, state: Option<&RenderState>) {
        let Some(source) = self.request.sources.get(self.source) else {
            return;
        };
        let picture = self.kind == Some(Kind::Picture);
        let failed = if picture { self.picture.failed() } else { self.data.failed() };
        if let Some(failed) = failed {
            notice(ui, Tone::Crit, failed);
        }
        if picture {
            let shown = shown(&self.request, (source, &self.span), &self.picture);
            self.picture.answers(ui, answers, (&shown, state));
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
            Some(Kind::Picture) | None => None,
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
