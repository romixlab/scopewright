//! What of a track can be exported to which format.

use crate::first::{bounded, first};
use crate::{Chosen, Modules, OpenError, Opened, datasets, frames, items, levels, series, spectrogram, spectrum};
use eventfull_export_host::api::{DataOwned, ExportErrorOwned, ShapeKind, TrackOwned};
use eventfull_export_host::{BlockSource, ExportError, Recording, Source, SourceError};
use eventfull_export_module::Items;
use sw_api_types::{DataPathOwned, TrackId};
use sw_capture::Captures;
use sw_exports_api::{EXPORT_OFFERS_MAX, ExportKind, ExportOfferOwned};
use ww_api::prelude::MaxLen;

/// Why a track has no spectrum.
const NO_SERIES: &str = "A spectrum needs a series of numbers sampled at a rate, such as a sound or an ADC channel.";

/// Why a format is off for a table.
const NO_TABLES: &str = "This format holds recordings over time, not the rows and columns of a table. CSV, Excel and JSON do.";

/// What a track without its data answers to a read.
const NO_DATA: &str = "only the head of the track is there";

/// Every kind of export of `track` in every format of `modules` that writes the kind, with the reason where the track
/// does not allow it.
pub fn offers(modules: &Modules, captures: &Captures, track: TrackId) -> MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX> {
    let no_spectrum = sw_jobs::series::series_of(captures.store(), track).is_none().then_some(NO_SERIES);
    let levels_of_bins = spectrum::head(captures, "Spectrum".to_owned());
    let samples = series::head(captures, track);
    // A lane that is not exported as samples says so itself.
    let runs = if samples.is_ok() {
        series::run_heads(captures, track)
    } else {
        Ok(Vec::new())
    };
    let none = Ok(Vec::new());
    let grid = spectrogram::head(captures, track);
    let kinds = [
        (ExportKind::Spectrum, ShapeKind::Table, no_spectrum),
        (ExportKind::Series, ShapeKind::Samples, samples.as_ref().err().copied()),
        (ExportKind::Items, ShapeKind::Table, items::off(captures, track)),
        (ExportKind::Frames, ShapeKind::CanFrames, frames::off(captures, track)),
        (ExportKind::Levels, ShapeKind::Levels, levels::off(captures, track)),
        (ExportKind::Spectrogram, ShapeKind::Grid, grid.as_ref().err().copied()),
    ];
    // A format whose own settings do not read is a fault of its module, told when it is chosen.
    let formats: Vec<Chosen> = modules.every().flatten().collect();
    let of = |(kind, shape, off): (ExportKind, ShapeKind, Option<&'static str>)| {
        let as_stored = kind == ExportKind::Series;
        let takes = formats.iter().filter(move |format| {
            format.takes(shape) || format.takes(ShapeKind::Table) || (as_stored && format.takes(ShapeKind::SampleBlocks))
        });
        let head = match kind {
            ExportKind::Series => {
                samples
                    .as_ref()
                    .ok()
                    .map(|heads| Heads { runs: &runs, blocks: Some(&heads.blocks), track: &heads.samples })
            }
            ExportKind::Spectrum => Some(Heads { track: &levels_of_bins, runs: &none, blocks: None }),
            ExportKind::Spectrogram => grid.as_ref().ok().map(|head| Heads { track: head, runs: &none, blocks: None }),
            _ => None,
        };
        takes.map(move |format| {
            let off = off.map(str::to_owned);
            // A type, a rate or a size the format does not take, told before anything is written.
            let unfit = || unfit(format, head?);
            ExportOfferOwned {
                kind,
                format: bounded(format.id()),
                off: off.or_else(unfit).as_deref().map(bounded),
            }
        })
    };
    first(kinds.into_iter().flat_map(of))
}

/// The rows of the table at `path`, and what the steps found that made it, in every format of `modules`, with the reason
/// where a format or the table does not allow it. No cell is read.
///
/// # Errors
///
/// [OpenError] where no table lies there, or what is said of it does not read.
pub fn table_offers(
    modules: &Modules,
    captures: &Captures,
    path: &DataPathOwned,
) -> Result<MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX>, OpenError> {
    let kinds = [
        (ExportKind::Table, Ok(datasets::head(captures, path)?)),
        (ExportKind::Findings, datasets::findings_head(captures, path)?),
    ];
    let (formats, none): (Vec<Chosen>, _) = (modules.every().flatten().collect(), Ok(Vec::new()));
    let of = |(kind, head): &(ExportKind, Result<TrackOwned, &'static str>)| {
        let offer = |format: &Chosen| ExportOfferOwned {
            kind: *kind,
            format: bounded(format.id()),
            off: match head {
                Ok(_) if !format.takes(ShapeKind::Table) => Some(bounded(NO_TABLES)),
                Ok(head) => unfit(format, Heads { track: head, runs: &none, blocks: None }).as_deref().map(bounded),
                Err(why) => Some(bounded(why)),
            },
        };
        formats.iter().map(offer).collect::<Vec<_>>()
    };
    Ok(first(kinds.iter().flat_map(of)))
}

/// What a format is asked about a track before its data is read.
#[derive(Clone, Copy)]
struct Heads<'a> {
    /// The track as columns.
    track: &'a TrackOwned,
    /// Its runs apart; none where it has none.
    runs: &'a Result<Vec<TrackOwned>, OpenError>,
    /// The track as the blocks the store holds, or why it does not go out so; `None` for one that is no samples.
    blocks: Option<&'a Result<TrackOwned, &'static str>>,
}

/// Why `format` does not take the data of `heads`, or of its runs where it holds them apart; `None`: it does.
fn unfit(format: &Chosen, Heads { track, runs, blocks }: Heads<'_>) -> Option<String> {
    let is_apart = track.shape.kind().is_some_and(|shape| format.takes_runs(shape));
    let runs = match runs {
        Ok(runs) => runs.clone(),
        Err(why) if is_apart => return Some(why.to_string()),
        Err(_) => Vec::new(),
    };
    let head = Opened::of(track.name.clone(), Box::new(Head(track.clone())))
        .with_runs(move || Ok(runs.into_iter().map(|run| Box::new(Head(run)) as Box<dyn Source>).collect()));
    let is_only_stored = !format.takes(ShapeKind::Samples) && !format.takes(ShapeKind::Table);
    let head = match blocks {
        Some(Ok(blocks)) => {
            let blocks = Head(blocks.clone());
            head.with_blocks(move || Ok(vec![Box::new(blocks)]))
        }
        Some(Err(why)) if is_only_stored => return Some((*why).to_owned()),
        _ => head,
    };
    let (title, given) = match head.fit(format).and_then(Opened::parts) {
        Ok(parts) => parts,
        Err(error) => return Some(error.to_string()),
    };
    match format.check(&title, &given) {
        Ok(_) => None,
        Err(ExportError::Module(ExportErrorOwned::Unfit { reason, .. } | ExportErrorOwned::Setting { reason, .. })) => Some(reason),
        Err(error) => Some(error.to_string()),
    }
}

/// A track without its data, which a question about its format does not need.
struct Head(TrackOwned);

impl Source for Head {
    fn track(&self) -> &TrackOwned {
        &self.0
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        Ok(None)
    }
}

impl BlockSource for Head {
    fn track(&self) -> &TrackOwned {
        &self.0
    }

    fn blocks(&mut self, _input: usize) -> Result<Recording, SourceError> {
        Err(NO_DATA.into())
    }

    fn items(&mut self, _input: usize) -> Result<Items, SourceError> {
        Err(NO_DATA.into())
    }
}
