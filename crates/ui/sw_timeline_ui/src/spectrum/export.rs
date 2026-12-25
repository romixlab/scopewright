//! What the Spectrum view gives an export (FILE-15): the span, the settings and the channels it shows, to a file
//! through the export window or to the clipboard. The export computes the spectrum again from the series, so another
//! span is a choice of the window. The window offers all else of the track too, and a picture of the view (TL-61).

use super::{Shown, picture::Picture};
use crate::exporting::{Windows, other_project, range, source, spans};
use sw_api::sw_session_api::{ExportKind, ExportWhatOwned, SpectrumExportOwned, SpectrumWindow};
use sw_capture::Captures;
use sw_commands::Commands;
use sw_export_ui::{ExportRequest, First};
use sw_panels::{Api, Failed, Home, notice};
use sw_sound::WindowKind;
use ve_basics::calls::im_promise::Promise;
use ve_theme::menu::LinkButton;
use ww_api::prelude::MaxLen;

/// A way out of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    /// The table on the clipboard.
    Copy,
    /// The export window.
    Export,
}

/// Why each way out of the view cannot be taken now, if it cannot.
pub(super) type Off<'a> = &'a dyn Fn(Take) -> Option<&'static str>;

impl Take {
    /// What its button says.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Export => "Export…",
        }
    }

    /// What its button does.
    pub(super) const fn about(self) -> &'static str {
        match self {
            Self::Copy => {
                "Puts the spectrum shown on the clipboard as a table, a row per frequency and a column per channel, which \
                 a spreadsheet pastes as cells."
            }
            Self::Export => {
                "Writes a file: the spectrum for another program, the series itself or a picture of the view. Asks which, the \
                 span, the format and where to."
            }
        }
    }
}

/// Transient: the view's export windows, the one open last and those whose jobs go on unseen, and the copy under way.
#[derive(Default)]
pub(super) struct Export {
    windows: Windows,
    copying: Option<Promise<String, Failed>>,
}

impl Export {
    /// Opens the window that asks how `request` is exported, with `view` to draw.
    pub(super) fn open(&mut self, request: ExportRequest, view: Picture) {
        self.windows.open(request, Box::new(view));
    }

    /// Puts the table of `what` on the clipboard.
    pub(super) fn copy(&mut self, api: &Api, what: SpectrumExportOwned) {
        self.copying = Some(sw_export_ui::copy(api, ExportWhatOwned::Spectrum(what)));
    }

    /// Shows the window in the OS window of `ctx`, which `home` is, and tells of the copy as they go on.
    pub(super) fn ui(&mut self, ctx: &egui::Context, (api, home): (&Api, &Home)) {
        self.windows.show(ctx, (api, home));
        let Some(copying) = &mut self.copying else { return };
        if copying.is_waiting() {
            ctx.request_repaint();
            return;
        }
        match copying.take() {
            Some(Ok(text)) => {
                ctx.copy_text(text);
                notice::raise(ctx, "Copied", "The spectrum is on the clipboard as a table");
            }
            Some(Err(error)) => notice::raise(ctx, "Not copied", error.to_string()),
            None => {}
        }
        self.copying = None;
    }
}

/// Why what is `shown` cannot be taken out by `take` now, if it cannot: `other` where it is of another project than the one
/// in front, whose commands reach that one alone.
pub(super) fn off(take: Take, shown: Option<&Shown>, other: Option<&'static str>) -> Option<&'static str> {
    if shown.is_none_or(|shown| shown.spectrum.is_none()) {
        return Some("No spectrum is shown yet: select a span on the timeline");
    }
    match take {
        Take::Copy => other,
        // a picture needs no command: the window says why the data is off
        Take::Export => None,
    }
}

/// The menu of the `plot`; what was clicked in it. `off` says why an entry cannot be taken.
pub(super) fn menu(plot: &egui::Response, off: Off<'_>) -> Option<Take> {
    let mut taken = None;
    plot.context_menu(|ui| {
        for take in [Take::Export, Take::Copy] {
            if ui.add(LinkButton::new(take.name()).tooltip(take.about()).disabled_because(off(take))).clicked() {
                taken = Some(take);
                ui.close();
            }
        }
    });
    taken
}

/// The spectrum `shown`, as computed.
pub(super) fn what(shown: &Shown) -> SpectrumExportOwned {
    let target = shown.ask.target;
    SpectrumExportOwned {
        track: target.track,
        span: Some(range(target.span)),
        fft: shown.ask.settings.fft,
        window: window_of(shown.ask.settings.window),
        channels: MaxLen::default(),
    }
}

/// What the view offers to export of what it has `shown` and of the track it is of, over the span shown at first. `view` is
/// its picture.
pub(super) fn request(
    ctx: &egui::Context,
    (commands, captures): (&Commands, &Captures),
    (shown, view): (&Shown, &Picture),
) -> ExportRequest {
    let target = shown.ask.target;
    let mut source = source(commands, captures, target.track.track);
    // with the settings the view shows it with
    source.whats.retain(|what| !matches!(what, ExportWhatOwned::Spectrum(_)));
    source.whats.insert(0, ExportWhatOwned::Spectrum(what(shown)));
    ExportRequest {
        sources: vec![source],
        picture: view.request(),
        first: First::Kind(ExportKind::Spectrum),
        spans: spans(ctx, captures, (Some(target.span), "The span this view shows the spectrum of")),
        no_data: other_project(commands, captures).map(str::to_owned),
    }
}

/// The commands' name of `window`.
const fn window_of(window: WindowKind) -> SpectrumWindow {
    match window {
        WindowKind::Hann => SpectrumWindow::Hann,
        WindowKind::BlackmanHarris => SpectrumWindow::BlackmanHarris,
        WindowKind::Rectangular => SpectrumWindow::Rectangular,
        WindowKind::Unknown(kind) => SpectrumWindow::Unknown(kind),
    }
}
