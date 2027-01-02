//! Session files of sigrok, `PulseView` and `sigrok-cli` (`.sr`), version 2 of the format.
//!
//! A session file is a ZIP file, described at <https://sigrok.org/wiki/File_format:Sigrok/v2>:
//!
//! - `version` holds the number 2.
//! - `metadata` is a text with the rate and the names of the channels: [Metadata].
//! - `logic-1-1`, `logic-1-2` and so on hold the samples of all digital channels, a bit for each: [Samples] and [Bits].
//! - `analog-1-5-1` and so on hold the samples of one analog channel, in volts, as little-endian `f32`.
//!
//! Protocol decoders are not part of a session file, so it has no decoded tables.

mod chunks;
mod metadata;
mod samples;
mod write;

use crate::curve::NANOS_A_SECOND;
use crate::lane::{Lane, early};
use crate::recording::{Channels, fits};
use crate::told::Told;
use crate::zip::{self, Directory, End, Entry, FILE_HEAD_LEN, LONG_END_LEN, TAIL_MAX, UNPACKED_STEP_MAX, Unpacker, ZipError};
use chunks::{Chunks, chunks};
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::tables::{JobErrorOwned, Place, sentence};
use eventfull_reader_module::{Desk, Reader, Result as ReadResult, Work, too_large, unfit};
pub use metadata::{ANALOGS_MAX, Analog, Logic, METADATA_MAX, Metadata, MetadataError};
pub use samples::{Bits, Samples};
use sw_capture::Tick;
use ww_si::exact_units::Ratio64;
use ww_si::{Bytes, Count};

/// The id of the reader.
pub const SIGROK: &str = "sigrok";
/// The extensions of session files, in lower case.
pub const SIGROK_EXTENSIONS: &[&str] = &["sr"];
/// Most bytes of samples, once unpacked.
pub const UNPACKED_MAX: Bytes<u64> = Bytes::new(1 << 40);

/// The bytes of an analog sample.
const ANALOG_UNIT: Bytes<u32> = Bytes::new(4);
/// The file with the version of the format.
const VERSION_FILE: &str = "version";
/// The version that is read.
const VERSION: &str = "2";
/// The longest version.
const VERSION_MAX: Bytes<u64> = Bytes::new(64);
/// The file that describes the capture.
const METADATA_FILE: &str = "metadata";
/// The rate of a file that says none.
const RATE_UNSAID: Ratio64 = Ratio64::int(1_000_000).expect("above zero");

/// Reads session files of sigrok.
pub(crate) struct Sigrok;

impl Reader for Sigrok {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: SIGROK.to_owned(),
            label: "sigrok captures".to_owned(),
            about:
                "Reads a session file of sigrok or PulseView: its digital channels as a lane of signals and its analog channels as curves."
                    .to_owned(),
            extensions: SIGROK_EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            signatures: vec![],
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        if !file.head.starts_with(b"PK") {
            return None;
        }
        if has_extension(&file.file.name, SIGROK_EXTENSIONS) {
            return Some((Sure::Sure, "The file is a ZIP file called as sigrok calls its captures.".to_owned()));
        }
        // the name of the first file in it, and the length of that name before it
        let first = file.head.get(FILE_HEAD_LEN.get() as usize..).unwrap_or_default();
        let is_version = first.starts_with(VERSION_FILE.as_bytes()) && file.head.get(26).copied() == Some(VERSION_FILE.len() as u8);
        is_version.then(|| (Sure::Perhaps, "The file is a ZIP file that begins as the captures of sigrok do.".to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(read(request, desk))
    }
}

/// Whether the name of a file ends in one of `extensions`.
pub(crate) fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| extensions.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

/// The whole file is refused, as `why` says.
fn refused(why: &dyn core::fmt::Display) -> JobErrorOwned {
    unfit(Place::All, sentence(&format!("It is no capture of sigrok that can be read: {why}.")))
}

/// Where the samples of the digital channels are.
struct LogicParts {
    /// Where the bit of each channel lies in a sample.
    bits: Bits,
    /// The bytes of a sample.
    unit: Bytes<u32>,
    /// The nanoseconds from one sample to the next.
    period: Ratio64,
    chunks: Chunks,
}

/// What the files of the samples are, each with the channel it is of.
struct Parts {
    logic: Option<LogicParts>,
    /// In the order of the curves.
    analogs: Vec<Chunks>,
}

async fn read(request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let entries = entries(&mut desk).await?;
    let version = text(&mut desk, &entries, VERSION_FILE, VERSION_MAX).await?;
    let version = String::from_utf8_lossy(&version).trim().to_owned();
    if version != VERSION {
        let why = format!("its format has version {version:?}, and version {VERSION} is read. Open and save it with a current PulseView");
        return Err(refused(&why));
    }
    let metadata = text(&mut desk, &entries, METADATA_FILE, METADATA_MAX).await?;
    let metadata = Metadata::read(&metadata).map_err(|error| refused(&error))?;
    let mut told = Told::default();
    let (channels, parts) = channels(metadata, &entries, &mut told)?;
    let wanted = desk.choose(channels.found(&request.file.name, told)?).await;
    let size = Bytes::new(desk.size());
    match wanted.recordings.first() {
        Some(recording) => write::write((desk.open(recording).await?, size), &channels, &parts).await,
        None => Ok(RestOwned::default()),
    }
}

/// The files in the session file.
async fn entries(desk: &mut Desk) -> ReadResult<Vec<Entry>> {
    let size = desk.size();
    let tail = size.min(TAIL_MAX.get());
    let tail = desk.bytes(size - tail, tail).await?;
    let directory: Directory = match zip::end(&tail).map_err(|error| refused(&error))? {
        End::Here(directory) => directory,
        End::Long(at) => {
            let bytes = desk.bytes(at.get(), LONG_END_LEN.get()).await?;
            zip::long_end(&bytes).map_err(|error| refused(&error))?
        }
    };
    let bytes = desk.bytes(directory.at.get(), directory.len.get()).await?;
    desk.rest(None).await;
    let entries = zip::entries(&directory, &bytes).map_err(|error| refused(&error))?;
    // a few bytes that many parts share would unpack to far more than the file can hold
    let packed = entries.iter().fold(0, |sum: u64, entry| sum.saturating_add(entry.packed_len.get()));
    if packed > size {
        return Err(refused(&"its parts have more bytes than the file, so it is cut or damaged"));
    }
    Ok(entries)
}

/// The unpacked bytes of the file `name`, at most `most`.
async fn text(desk: &mut Desk, entries: &[Entry], name: &str, most: Bytes<u64>) -> ReadResult<Vec<u8>> {
    let entry = entries.iter().find(|entry| entry.name == name);
    let entry = entry.ok_or_else(|| refused(&format!("it has no part called {name}")))?;
    if entry.len.get() > most.get() || entry.packed_len.get() > most.get() {
        return Err(too_large(sentence(&format!("Its part {name} has more than {} bytes.", most.get()))));
    }
    let damaged = |error: ZipError| refused(&format!("its part {name} does not read, as {error}"));
    let unpacker = entry.unpacker().map_err(damaged)?;
    let head = desk.bytes(entry.at.get(), FILE_HEAD_LEN.get()).await?;
    let first = entry.first_byte(&head).map_err(damaged)?;
    let packed = desk.bytes(first.get(), entry.packed_len.get()).await?;
    unpacked(unpacker, &packed).map_err(damaged)
}

/// All that `packed` unpacks to.
fn unpacked(mut unpacker: Unpacker, packed: &[u8]) -> Result<Vec<u8>, ZipError> {
    let (mut text, mut piece, mut used) = (Vec::new(), Vec::new(), 0);
    loop {
        let taken = unpacker.step(packed.get(used..).unwrap_or_default(), &mut piece)?;
        used += taken.get() as usize;
        text.extend_from_slice(&piece);
        if taken.get() == 0 && piece.is_empty() {
            break;
        }
    }
    unpacker.finish().map(|()| text)
}

/// The channels that `metadata` names, with the files of their samples among `entries`.
fn channels(metadata: Metadata, entries: &[Entry], told: &mut Told) -> ReadResult<(Channels, Parts)> {
    let rate = metadata.rate.unwrap_or(RATE_UNSAID);
    if metadata.rate.is_none() {
        told.doubt("The file does not say its rate. It is shown as if it had 1 million samples a second.");
    }
    if metadata.others > 0 {
        told.left_out(format!("Further devices of the capture: {}. Only the first one is read.", metadata.others));
    }
    let period = NANOS_A_SECOND.checked_div(rate).ok_or_else(|| refused(&"no time can be counted with its rate"))?;
    let (mut channels, mut parts) = (Channels::default(), Parts { logic: None, analogs: vec![] });
    if let Some(Logic { file, unit, lines }) = metadata.logic {
        let chunks = chunks(entries, &file, told);
        let samples = Count::new(checked(&chunks, period, unit)?);
        let bits = Bits::of(&lines);
        parts.logic = Some(LogicParts { bits, unit, period, chunks });
        channels.lane = Some(Lane { lines, rate, early: early(period), samples });
    }
    for analog in metadata.analogs {
        let chunks = chunks(entries, &analog.file, told);
        let samples = Count::new(checked(&chunks, period, ANALOG_UNIT)?);
        channels.curve(&analog.name, period, samples);
        parts.analogs.push(chunks);
    }
    let has_samples = parts
        .logic
        .iter()
        .map(|logic| &logic.chunks)
        .chain(&parts.analogs)
        .any(|chunks| chunks.len.get() > 0);
    if !has_samples {
        return Err(refused(&"it has no samples"));
    }
    Ok((channels, parts))
}

/// The samples of `unit` bytes in `chunks`, where they are not too many and end before the timeline does.
fn checked(chunks: &Chunks, period: Ratio64, unit: Bytes<u32>) -> ReadResult<u64> {
    if chunks.len.get() > UNPACKED_MAX.get() {
        return Err(too_large("Its samples have more than 1 TiB once unpacked.".to_owned()));
    }
    let samples = chunks.len.get() / u64::from(unit.get().max(1));
    if !fits(Tick(0), period, Count::new(samples)) {
        return Err(refused(&"it is longer than the timeline, some 292 years"));
    }
    Ok(samples)
}

/// The packed bytes that are read at once.
const PACKED_PIECE: Bytes<u64> = Bytes::new(UNPACKED_STEP_MAX.get() as u64);
