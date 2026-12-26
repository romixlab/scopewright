//! The reader of CSV, pasted tables and other separated text (DATA-15).
//!
//! `sw_import_csv` guesses and reads; here its choices are settings, its reasons are notes and its report is the end of
//! the work. A setting that is not set is guessed, beside those that are.

mod cells;
mod error;
mod found;
mod plan;
mod report;
mod roles;
mod settings;
mod signs;

pub use settings::{
    CsvColumn, CsvColumnOwned, CsvDecimal, CsvEncoding, CsvKind, CsvLine, CsvQuote, CsvRole, CsvRoleOwned, CsvSeparator, CsvSettings,
    CsvSettingsOwned,
};

use cells::Rows;
use error::refused;
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::{Desk, Group as _, Module, Reader, Result, Work, settings as read_settings};
use found::found;
use plan::Plan;
use sw_import_csv::{BLOCK_CELLS_MAX, SAMPLE_BYTES_MAX};
use ww_si::Ppm;

/// How much of the text is asked for at a time: read in far less than a tenth of a second.
const PIECE_BYTES_MAX: u64 = 256 << 10;

/// `module` with this reader and its settings.
pub(crate) fn add(module: Module) -> Module {
    module.group::<CsvSettingsOwned>().reader(Csv)
}

/// The reader.
struct Csv;

impl Reader for Csv {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: crate::CSV.into(),
            label: "CSV and other text tables".into(),
            about: "Reads tables written as text: cells between commas, semicolons, tabs, bars or spaces. It guesses how the text \
                    is written and says why; each guess can be corrected."
                .into(),
            extensions: ["csv", "tsv", "tab", "txt", "dat", "asc"].map(String::from).into(),
            // text has none
            signatures: vec![],
            settings: vec![CsvSettingsOwned::ID.into()],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        Some(signs::recognise(file))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<Result<RestOwned>> {
        Box::pin(read(request, desk))
    }
}

async fn read(request: RequestOwned, mut desk: Desk) -> Result<RestOwned> {
    let settings: CsvSettingsOwned = read_settings(&request.settings)?;
    let size = desk.size();
    let looked_at = u64::try_from(SAMPLE_BYTES_MAX).unwrap_or(u64::MAX);
    let sample = desk.bytes(0, size.min(looked_at)).await?;
    let plan = Plan::new(&sample, sample.len() as u64 == size, &settings)?;
    drop(sample);
    desk.choose(found(&request.file.name, &plan)).await;
    rows(&mut desk, &plan).await
}

/// Reads the text from its first byte to its last and gives its rows.
async fn rows(desk: &mut Desk, plan: &Plan) -> Result<RestOwned> {
    let dialect = plan.choices.dialect;
    let mut reader = sw_import_csv::Reader::new(plan.choices.clone()).map_err(|error| refused(&error, dialect.quote))?;
    let mut rows = Rows::default();
    let size = desk.size();
    let mut at = 0;
    while at < size {
        let piece = desk.bytes(at, (size - at).min(PIECE_BYTES_MAX)).await?;
        at += piece.len() as u64;
        take(desk, (&mut reader, &mut rows), &piece, plan).await?;
        desk.rest(Some(share(at, size))).await;
    }
    let (last, report) = reader.finish().map_err(|error| refused(&error, dialect.quote))?;
    if let Some(block) = last {
        rows.give(desk, block).await?;
    }
    Ok(report::rest(&report, plan))
}

/// Reads the next `piece` of the text and gives the rows it completes.
async fn take(desk: &mut Desk, (reader, rows): (&mut sw_import_csv::Reader, &mut Rows), piece: &[u8], plan: &Plan) -> Result<()> {
    for part in parts(piece, plan.lines_max()) {
        let mut blocks = Vec::new();
        let read = reader.read(part, |block| blocks.push(block));
        for block in blocks {
            rows.give(desk, block).await?;
        }
        read.map_err(|error| refused(&error, plan.choices.dialect.quote))?;
    }
    Ok(())
}

/// `piece` cut behind every line end number `lines_max`: the rows of a part fill one block at most, however short they
/// are.
fn parts(piece: &[u8], lines_max: usize) -> impl Iterator<Item = &[u8]> {
    let mut ends = 0;
    // each line has one of these bytes at its end, in every encoding
    piece.split_inclusive(move |byte| {
        ends += usize::from(matches!(*byte, b'\n' | b'\r'));
        let is_full = ends >= lines_max;
        if is_full {
            ends = 0;
        }
        is_full
    })
}

/// How much of `size` bytes `done` are.
fn share(done: u64, size: u64) -> Ppm<u32> {
    let millionths = u128::from(done) * 1_000_000 / u128::from(size.max(1));
    Ppm::new(u32::try_from(millionths).unwrap_or(1_000_000))
}

impl Plan {
    /// The most lines read at a time.
    fn lines_max(&self) -> usize {
        (BLOCK_CELLS_MAX / self.columns.len().max(1)).max(1)
    }
}
