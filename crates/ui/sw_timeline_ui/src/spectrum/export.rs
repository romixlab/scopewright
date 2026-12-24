//! What the Spectrum view gives an export (FILE-15): the span, the settings and the channels it shows, to a file
//! through the export window or to the clipboard. The export computes the spectrum again from the series, so another
//! span is a choice of the window.

use super::Shown;
use crate::linked;
use std::sync::Arc;
use sw_api::sw_session_api::{ExportWhatOwned, SpectrumExportOwned, SpectrumWindow};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionTime, TimeRange};
use sw_capture::{Captures, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{ExportRequest, ExportWindow, SpanChoice};
use sw_panels::{Api, Failed, notice};
use sw_sound::{WindowKind, channel_name};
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
            Self::Export => "Writes the spectrum to a file for another program: asks the format, the span and where to.",
        }
    }
}

/// Most exports followed at once: past it the oldest goes on without a notice at its end.
const FOLLOWED_MAX: usize = 8;

/// Transient: the view's export windows, the one open last and those whose jobs go on unseen, and the copy under way.
#[derive(Default)]
pub(super) struct Export {
    windows: Vec<ExportWindow>,
    copying: Option<Promise<String, Failed>>,
}

impl Export {
    /// Starts what was `taken`, and shows the window and tells of the copy as they go on.
    pub(super) fn ui(&mut self, ctx: &egui::Context, api: &Api, taken: Option<(Take, ExportRequest)>) {
        match taken {
            Some((Take::Copy, request)) => self.copying = Some(sw_export_ui::copy(api, request.what)),
            Some((Take::Export, request)) => {
                if self.windows.len() == FOLLOWED_MAX {
                    self.windows.remove(0);
                }
                self.windows.push(ExportWindow::new(request));
            }
            None => {}
        }
        self.windows.retain_mut(|window| window.show(ctx, api));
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

/// Why what is `shown` of `captures` cannot be exported now.
pub(super) fn off(shown: Option<&Shown>, (commands, captures): (&Commands, &Captures)) -> Option<&'static str> {
    if shown.is_none_or(|shown| shown.spectrum.is_none()) {
        Some("No spectrum is shown yet: select a span on the timeline")
    } else if !Arc::ptr_eq(captures.store(), commands.captures().store()) {
        Some("This view shows another project than the one in front: bring its project to the front to export it")
    } else {
        None
    }
}

/// The menu of the `plot`; what was clicked in it. `off` says why nothing can be exported.
pub(super) fn menu(plot: &egui::Response, off: Option<&str>) -> Option<Take> {
    let mut taken = None;
    plot.context_menu(|ui| {
        for take in [Take::Export, Take::Copy] {
            if ui.add(LinkButton::new(take.name()).tooltip(take.about()).disabled_because(off)).clicked() {
                taken = Some(take);
                ui.close();
            }
        }
    });
    taken
}

/// What the view offers to export of what it has `shown`: as computed, over the span shown at first.
pub(super) fn request(ctx: &egui::Context, captures: &Captures, shown: &Shown) -> ExportRequest {
    let target = shown.ask.target;
    let window = linked::view_context(ctx, captures.clock().key()).get().1.window;
    let visible = window
        .ok_or_else(|| "No timeline shows a span yet".to_owned())
        .and_then(|window| window.visible(captures.clock()).map_err(|error| error.to_string()));
    let spans = vec![
        SpanChoice {
            label: "Selection",
            about: "The span this view shows the spectrum of".to_owned(),
            span: Ok(Some(range(target.span))),
        },
        SpanChoice {
            label: "Visible",
            about: "What the timeline shows now".to_owned(),
            span: visible.map(|span| Some(range(span))),
        },
        SpanChoice {
            label: "All",
            about: "The whole series; of a long one, pieces spread evenly over it".to_owned(),
            span: Ok(None),
        },
    ];
    let count = shown.spectrum.as_ref().map_or(0, |spectrum| spectrum.channels.len());
    let what = SpectrumExportOwned {
        track: target.track,
        span: Some(range(target.span)),
        fft: shown.ask.settings.fft,
        window: window_of(shown.ask.settings.window),
        channels: MaxLen::default(),
    };
    ExportRequest {
        what: ExportWhatOwned::Spectrum(what),
        spans,
        channels: (0..count).map(|channel| channel_name(channel, (count, shown.sound))).collect(),
    }
}

/// `span` in session time: a tick of the session's clock is a nanosecond.
fn range(span: TickSpan) -> TimeRange {
    let time = |ticks: i64| SessionTime::new(Nanos::new(ticks));
    TimeRange { start: time(span.start().0), end: time(span.end().0) }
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
