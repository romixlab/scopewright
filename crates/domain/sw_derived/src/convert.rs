//! What a call asks for, as an export of the track is asked and as a table's run keeps it.

use eventfull_time::Tick;
use sw_api_types::{DataPathOwned, SessionTime, TimeRange, TrackRef};
use sw_capture::{Captures, ClockPlace};
use sw_data_api::{DeriveWhatOwned, NewDerivedOwned};
use sw_exports_api::{ExportWhatOwned, ItemsExport, SeriesExportOwned, SpectrumExportOwned};
use sw_items::derived_table::{DerivedTableOwned, DerivedWhatOwned, DerivedWindow};
use sw_session_api::SpectrumWindow;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The rows that `new` is made of, as the export of its track gives them; `None` for what a later version asks.
pub(crate) fn exported(new: &NewDerivedOwned) -> Option<ExportWhatOwned> {
    let (track, span, channels) = (new.track, new.range, MaxLen::default());
    let items = || ExportWhatOwned::Items(ItemsExport { track, span });
    Some(match &new.what {
        DeriveWhatOwned::Events { .. } | DeriveWhatOwned::Histogram { field: Some(_), .. } => items(),
        DeriveWhatOwned::Samples | DeriveWhatOwned::Histogram { field: None, .. } => {
            ExportWhatOwned::Series(SeriesExportOwned { track, span, channels })
        }
        DeriveWhatOwned::Spectrum { size, window } => {
            ExportWhatOwned::Spectrum(SpectrumExportOwned { track, span, fft: *size, window: *window, channels })
        }
        DeriveWhatOwned::Unknown(_) => return None,
    })
}

/// `what` as it is saved; `None` for what a later version asks.
pub(crate) fn saved(what: &DeriveWhatOwned) -> Option<DerivedWhatOwned> {
    Some(match what {
        DeriveWhatOwned::Events { fields } => DerivedWhatOwned::Events {
            fields: MaxLen::new(fields.iter().map(text).collect::<Option<_>>()?).ok()?,
        },
        DeriveWhatOwned::Samples => DerivedWhatOwned::Samples,
        DeriveWhatOwned::Histogram { field, bins } => DerivedWhatOwned::Histogram {
            field: field.as_ref().map(text).map_or(Some(None), |field| field.map(Some))?,
            bins: *bins,
        },
        DeriveWhatOwned::Spectrum { size, window } => DerivedWhatOwned::Spectrum { size: *size, window: saved_window(*window)? },
        DeriveWhatOwned::Unknown(_) => return None,
    })
}

fn saved_window(window: SpectrumWindow) -> Option<DerivedWindow> {
    Some(match window {
        SpectrumWindow::Rectangular => DerivedWindow::Rectangular,
        SpectrumWindow::Hann => DerivedWindow::Hann,
        SpectrumWindow::BlackmanHarris => DerivedWindow::BlackmanHarris,
        SpectrumWindow::Unknown(_) => return None,
    })
}

fn asked_window(window: DerivedWindow) -> Option<SpectrumWindow> {
    Some(match window {
        DerivedWindow::Rectangular => SpectrumWindow::Rectangular,
        DerivedWindow::Hann => SpectrumWindow::Hann,
        DerivedWindow::BlackmanHarris => SpectrumWindow::BlackmanHarris,
        DerivedWindow::Unknown(_) => return None,
    })
}

/// `text` under the limit of another type; `None` where it is longer.
fn text<const FROM: usize, const TO: usize>(text: &MaxLen<String, FROM>) -> Option<MaxLen<String, TO>> {
    MaxLen::new(text.as_str().to_owned()).ok()
}

/// The span of the table that `made` tells of, in the time of the session of `captures`: each session counts from a zero of its
/// own, and the table may be of an earlier one.
#[must_use]
pub fn span_now(captures: &Captures, made: &DerivedTableOwned) -> TimeRange {
    let lane = captures.store().timeline().and_then(|timeline| timeline.track(made.track)).ok();
    let place = lane.and_then(|lane| lane.clock).and_then(|clock| captures.placement().place(clock));
    // a track that is gone, or has no place on the session's clock, leaves the times as they were
    let then = ClockPlace::starting_at(Tick(made.shift.get()));
    let place = place.unwrap_or(then);
    let moved = |at: Nanos<i64>| {
        let on_track = then.search_floor(Tick(at.get()));
        SessionTime::new(Nanos::new(place.to_session(on_track).0))
    };
    TimeRange { start: moved(made.start), end: moved(made.end) }
}

/// What makes the table that `made` tells of once more, from what its track holds now in `captures`, in the place of the one at
/// `path`; `None` for one that a later version made.
#[must_use]
pub fn again(captures: &Captures, made: &DerivedTableOwned, path: DataPathOwned) -> Option<NewDerivedOwned> {
    let what = match &made.what {
        DerivedWhatOwned::Events { fields } => DeriveWhatOwned::Events {
            fields: MaxLen::new(fields.iter().map(text).collect::<Option<_>>()?).ok()?,
        },
        DerivedWhatOwned::Samples => DeriveWhatOwned::Samples,
        DerivedWhatOwned::Histogram { field, bins } => DeriveWhatOwned::Histogram {
            field: field.as_ref().map(text).map_or(Some(None), |field| field.map(Some))?,
            bins: *bins,
        },
        DerivedWhatOwned::Spectrum { size, window } => DeriveWhatOwned::Spectrum { size: *size, window: asked_window(*window)? },
        DerivedWhatOwned::Unknown(_) => return None,
    };
    let range = (!made.is_whole).then(|| span_now(captures, made));
    Some(NewDerivedOwned {
        path,
        track: TrackRef { run: made.run, track: made.track },
        range,
        what,
        note: MaxLen::default(),
        replace: true,
    })
}
