//! The readers behind the contract a reader module has (FILE-38, FILE-40), one for each format.
//!
//! A file is one recording. Its clock counts nanoseconds from the zero of the file. Its signals with levels are one bank, each
//! in its scopes. A real number, a text and an event is a track each, named by its scopes: `top.cpu.load`. So is every signal
//! of a file whose times may lie between two nanoseconds.
//!
//! The definitions are read first, and what they hold is told with the list of scopes. Only once the recording is wanted are
//! the changes read: of VCD and GHW in one go to the end of the file, of FST block by block.

mod found;
mod fst;
mod rest;
mod settings;
mod stream;

use crate::{FST_EXTENSIONS, GHW_EXTENSIONS, VCD_EXTENSIONS, ghw, vcd};
use core::fmt;
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::tables::{JobErrorOwned, Place, sentence};
use eventfull_reader_module::{Desk, Group as _, Module, Reader, Result as ReadResult, Work, settings as chosen, unfit};
pub use settings::{SCOPES_FIELD, SCOPES_GROUP, WaveSettings, WaveSettingsOwned};
use std::collections::BTreeSet;

/// The id of the reader of VCD files.
pub const VCD: &str = "vcd";
/// The id of the reader of FST files.
pub const FST: &str = "fst";
/// The id of the reader of GHW files.
pub const GHW: &str = "ghw";

/// The commands a VCD file may begin with.
const FIRST_WORDS: [&[u8]; 7] = [
    b"$date",
    b"$version",
    b"$timescale",
    b"$comment",
    b"$scope",
    b"$var",
    b"$enddefinitions",
];
/// What a file begins with that gzip or bzip2 packed.
const PACKED: [&[u8]; 2] = [b"\x1f\x8b", b"BZh"];

/// `module` with the readers of waveforms.
pub fn add(module: Module) -> Module {
    module.reader(Vcd).reader(Fst).reader(Ghw).group::<WaveSettingsOwned>()
}

/// What the app is told of a reader.
fn info((id, label): (&str, &str), about: &str, extensions: &[&str]) -> ReaderInfoOwned {
    ReaderInfoOwned {
        id: id.to_owned(),
        label: label.to_owned(),
        about: about.to_owned(),
        extensions: extensions.iter().map(|extension| (*extension).to_owned()).collect(),
        signatures: vec![],
        settings: vec![WaveSettingsOwned::ID.to_owned()],
    }
}

/// The scopes that `request` picks.
fn picks(request: &RequestOwned) -> ReadResult<BTreeSet<String>> {
    let settings = chosen::<WaveSettingsOwned>(&request.settings)?;
    Ok(settings.scopes.iter().cloned().collect())
}

/// Reads a file from its start to its end, from the definitions on that `begin` begins with the scopes that are picked.
fn in_pieces<D: stream::Definitions + 'static>(
    begin: fn(BTreeSet<String>) -> D,
    request: RequestOwned,
    desk: Desk,
) -> Work<ReadResult<RestOwned>> {
    Box::pin(async move { stream::read(begin(picks(&request)?), request, desk).await })
}

/// Why a file is not read.
fn refused(why: &dyn fmt::Display) -> JobErrorOwned {
    unfit(Place::All, sentence(&why.to_string()))
}

/// Reads VCD files.
struct Vcd;

impl Reader for Vcd {
    fn info(&self) -> ReaderInfoOwned {
        let about = "Reads the signals of a simulation or a logic analyzer from a VCD file, each as a lane named by its scopes.";
        info((VCD, "VCD waveforms"), about, VCD_EXTENSIONS)
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let head = file.head.trim_ascii_start();
        let is_known = FIRST_WORDS.iter().any(|word| {
            let next = head.strip_prefix(*word).map(|rest| rest.first());
            next.is_some_and(|next| next.is_none_or(u8::is_ascii_whitespace))
        });
        is_known.then(|| (Sure::Sure, "The file begins with a command as VCD files do.".to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        in_pieces(vcd::Head::new, request, desk)
    }
}

/// Reads FST files.
struct Fst;

impl Reader for Fst {
    fn info(&self) -> ReaderInfoOwned {
        let about =
            "Reads the signals of a simulation from an FST file of GTKWave, Verilator, Icarus or NVC, each as a lane named by its scopes.";
        info((FST, "FST waveforms"), about, FST_EXTENSIONS)
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let is_known = crate::fst::is_known(&file.head, file.file.size);
        is_known.then(|| (Sure::Sure, "The file begins with a block as FST files do.".to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(async move { fst::read(picks(&request)?, request, desk).await })
    }
}

/// Reads GHW files.
struct Ghw;

impl Reader for Ghw {
    fn info(&self) -> ReaderInfoOwned {
        let about = "Reads the signals of a VHDL simulation from a GHW file of GHDL, each as a lane named by its scopes.";
        info((GHW, "GHW waveforms"), about, GHW_EXTENSIONS)
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        if file.head.starts_with(ghw::MAGIC) {
            return Some((Sure::Sure, "The file begins with the name of the format, GHDLwave.".to_owned()));
        }
        let name = file.file.name.to_ascii_lowercase();
        let is_packed = name.ends_with(".ghw") && PACKED.iter().any(|begin| file.head.starts_with(begin));
        is_packed.then(|| (Sure::No, "The file is packed with gzip or bzip2. Unpack it first.".to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        in_pieces(ghw::Head::new, request, desk)
    }
}
