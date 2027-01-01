//! The exports of Saleae Logic 2: "Export Raw Data" as Binary, a file for each channel, and as CSV, with a column for each.
//!
//! - [binary] and [csv] read the two formats as Saleae's support site documents them.
//! - [times] finds the grid the changes of a digital channel are put on, as most exports do not say the rate.
//! - [place] puts the runs of a binary file on the timeline.
//!
//! What is inside a `.sal` file is not documented: Saleae says it may change with any version. So none is read, and a person
//! is told which export to make. The tables of decoders are a CSV of their own, without a documented form; the reader of
//! data files takes them as tables.

pub mod binary;
mod channel;
pub mod csv;
mod fill;
mod input;
pub mod place;
mod rows;
pub mod times;

use crate::recording::Channels;
use crate::sigrok::has_extension;
use crate::told::Told;
use binary::SIGNATURE;
use csv::Columns;
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::tables::{JobErrorOwned, Place, sentence};
use eventfull_reader_module::{Desk, Reader, Recording, Result as ReadResult, Work, unfit};
use place::Placement;
use sw_capture::Tick;
use times::Grid;
use ww_si::exact_units::Ratio64;
use ww_si::{Bytes, Nanos};

/// The id of the reader.
pub const SALEAE: &str = "saleae";
/// The extensions of the files of Logic 2, in lower case.
pub const SALEAE_EXTENSIONS: &[&str] = &["sal", "bin", "csv"];

/// The extension of the files that Logic 2 alone reads.
const OWN: &str = "sal";
/// What to do with such a file.
const OWN_REFUSED: &str = "Only Logic 2 itself reads a .sal file, as its form is not documented. Open it there, choose \
                           \"Export Raw Data\" with Binary or CSV as the format, and import the files it writes.";
/// The bytes a file is told by.
const HEAD_LEN: u64 = 16;

/// Reads the exports of Logic 2.
pub(crate) struct Saleae;

impl Reader for Saleae {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: SALEAE.to_owned(),
            label: "Saleae Logic 2 exports".to_owned(),
            about: "Reads what Saleae Logic 2 exports as raw data, Binary or CSV: digital channels as a lane, analog ones as curves."
                .to_owned(),
            extensions: SALEAE_EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            signatures: vec![],
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        if file.head.starts_with(SIGNATURE) {
            return Some((Sure::Sure, "The file begins as the binary export of Logic 2 does.".to_owned()));
        }
        if has_extension(&file.file.name, &[OWN]) {
            return Some((Sure::Sure, OWN_REFUSED.to_owned()));
        }
        let columns = rows::columns(&file.head, file.head.len() as u64 >= file.file.size);
        if columns.as_ref().is_ok_and(|columns| columns.is_digital || columns.has_trigger) {
            return Some((Sure::Sure, "The columns are those of the CSV export of Logic 2.".to_owned()));
        }
        // other files have these extensions too: without an answer the name alone would speak for this reader
        has_extension(&file.file.name, SALEAE_EXTENSIONS).then(|| match columns {
            Ok(_) => (
                Sure::Perhaps,
                "Logic 2 exports analog channels with these columns, and other programs write them too.".to_owned(),
            ),
            Err(why) => (Sure::No, sentence(&format!("It is no export of Logic 2 that can be read: {why}."))),
        })
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(read(request, desk))
    }
}

/// The whole file is refused, as `why` says.
fn refused(why: &dyn core::fmt::Display) -> JobErrorOwned {
    unfit(Place::All, sentence(&format!("It is no export of Logic 2 that can be read: {why}.")))
}

/// What a file holds, and how it is written.
struct Found {
    channels: Channels,
    told: Told,
    plan: Plan,
}

/// How the samples of a file are written.
enum Plan {
    /// A binary file, whose runs are placed on a grid.
    Binary { grid: Grid, placement: Placement },
    /// A CSV file of digital channels, which begins at `first`, and at `start` on the timeline.
    Levels {
        columns: Columns,
        grid: Grid,
        first: Nanos<i64>,
        start: Tick,
    },
    /// A CSV file of analog channels.
    Volts {
        columns: Columns,
        period: Ratio64,
        first: Nanos<i64>,
        start: Tick,
    },
}

/// Finds the channels of the file `name` by the format it has.
async fn find(desk: &mut Desk, name: &str) -> ReadResult<Found> {
    let head = desk.bytes(0, desk.size().min(HEAD_LEN)).await?;
    if head.starts_with(SIGNATURE) {
        channel::find(desk, name, &head).await
    } else if has_extension(name, &[OWN]) || head.starts_with(b"PK") {
        Err(unfit(Place::All, OWN_REFUSED))
    } else {
        rows::find(desk).await
    }
}

async fn read(request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let (name, size) = (&request.file.name, Bytes::new(desk.size()));
    let Found { channels, told, plan } = find(&mut desk, name).await?;
    let wanted = desk.choose(channels.found(name, told)?).await;
    let Some(recording) = wanted.recordings.first() else {
        return Ok(RestOwned::default());
    };
    let mut out = desk.open(recording).await?;
    let mut told = Told::default();
    write((&mut out, size), &channels, &plan, &mut told).await?;
    out.finish().await?;
    Ok(told.rest())
}

/// Writes the samples of `channels` as `plan` says.
async fn write((out, size): (&mut Recording<'_>, Bytes<u64>), channels: &Channels, plan: &Plan, told: &mut Told) -> ReadResult<()> {
    match (plan, &channels.lane) {
        (Plan::Binary { grid, placement }, Some(lane)) => channel::write_digital((out, size), (lane, grid), placement, told).await,
        (Plan::Binary { placement, .. }, None) => channel::write_analog((out, size), channels, placement).await,
        (Plan::Levels { columns, grid, first, start }, Some(lane)) => {
            rows::write_digital((out, size), (columns, lane), grid, (*first, *start), told).await
        }
        (Plan::Volts { columns, period, first, start }, _) => {
            rows::write_analog((out, size), (columns, channels), *period, (*first, *start), told).await
        }
        // a plan of levels always has its lane
        (Plan::Levels { .. }, None) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_reader_module::api::FileInfoOwned;

    fn sure(name: &str, head: &str) -> Option<Sure> {
        let file = FileInfoOwned { name: name.to_owned(), size: head.len() as u64 };
        let head = FileHeadOwned { file, head: head.as_bytes().to_vec() };
        Saleae.recognise(&head).map(|(sure, _)| sure)
    }

    fn is_sure(name: &str, head: &str) -> bool {
        sure(name, head) == Some(Sure::Sure)
    }

    #[test]
    fn a_file_that_only_ends_as_an_export_is_left_to_its_own_reader() {
        for (name, head) in [
            ("run.csv", "level;gain\n1,5;2\n"),
            ("a.csv", "a,b\n1,2\n"),
            ("a.csv", ""),
            ("firmware.bin", "\u{1}\u{2}"),
        ] {
            assert_eq!(sure(name, head), Some(Sure::No), "{name}: {head:?}");
        }
        assert_eq!(sure("analog.csv", "Time [s],VCC\n0,3.3\n"), Some(Sure::Perhaps), "the person may choose it");
        assert_eq!(sure("notes.txt", "a,b\n1,2\n"), None, "nothing speaks for it");
    }

    #[test]
    fn a_table_of_another_program_is_not_taken_for_an_export() {
        assert!(is_sure("digital.csv", "Time [s],SDA\n0,1\n0.5,0\n"));
        assert!(is_sure("analog.csv", "Trigger [s],Time [s],VCC\n0,0.1,3.3\n"), "it has a trigger");
        assert!(is_sure("anything", "<SALEAE>"));
        assert!(is_sure("a.sal", "PK"), "it is refused with the way out");
        for table in ["Time [s],U (V)\n0,3.3\n", "a,b\n1,2\n", ""] {
            assert!(!is_sure("a.csv", table), "{table:?}");
        }
    }
}
