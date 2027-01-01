//! The reader behind the contract a reader module has (FILE-38).
//!
//! A file is one recording. Its clock counts nanoseconds from the zero of the file. Each signal is a track, named by its
//! scopes: `top.cpu.clk`, so the scopes are groups.
//!
//! The definitions are read first, and what they hold is told with the list of scopes. Only once the recording is wanted are
//! the changes read, in one go to the end of the file.

mod found;
mod rest;
mod settings;

use crate::VCD_EXTENSIONS;
use crate::keep::Tracks;
use crate::vcd::{Changes, Head, Pause, Step};
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::tables::{Place, sentence};
use eventfull_reader_module::{Desk, Group as _, Module, Reader, Recording, Result as ReadResult, Work, settings as chosen, unfit};
pub use settings::{SCOPES_FIELD, SCOPES_GROUP, VcdSettings, VcdSettingsOwned};
use sw_pcap::share_read;
use ww_si::Bytes;

/// The id of the reader.
pub const VCD: &str = "vcd";

/// Bytes of the file that are read at once.
const PIECE: Bytes<u64> = Bytes::new(256 << 10);
/// The commands a file may begin with.
const FIRST_WORDS: [&[u8]; 7] = [
    b"$date",
    b"$version",
    b"$timescale",
    b"$comment",
    b"$scope",
    b"$var",
    b"$enddefinitions",
];

/// `module` with the reader of VCD files.
pub fn add(module: Module) -> Module {
    module.reader(Vcd).group::<VcdSettingsOwned>()
}

/// Reads VCD files.
struct Vcd;

impl Reader for Vcd {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: VCD.to_owned(),
            label: "VCD waveforms".to_owned(),
            about: "Reads the signals of a simulation or a logic analyzer from a VCD file, each as a lane named by its scopes.".to_owned(),
            extensions: VCD_EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            signatures: vec![],
            settings: vec![VcdSettingsOwned::ID.to_owned()],
        }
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
        Box::pin(read(request, desk))
    }
}

/// How much is read at the byte `at` of a file of `size` bytes, and whether the file ends with it.
fn piece(at: Bytes<u64>, size: Bytes<u64>) -> (u64, bool) {
    let left = size.get().saturating_sub(at.get());
    (left.min(PIECE.get()), left <= PIECE.get())
}

async fn read(request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let settings = chosen::<VcdSettingsOwned>(&request.settings)?;
    let size = Bytes::new(desk.size());
    let mut head = Head::new(settings.scopes.iter().cloned().collect());
    let mut at = Bytes::new(0);
    loop {
        let (length, is_last) = piece(at, size);
        let bytes = desk.bytes(at.get(), length).await?;
        if head.feed(bytes, is_last).map_err(|error| unfit(Place::All, sentence(&error.to_string())))? {
            break;
        }
        at = Bytes::new(at.get() + length);
        desk.rest(None).await;
    }
    if let Some(why) = found::nothing(head.signals()) {
        return Err(unfit(Place::All, why));
    }
    let step = head.step().unwrap_or_default();
    let tracks = Tracks::new(head.signals(), step);
    let found = found::found(&request.file.name, &head, &tracks)?;
    let wanted = desk.choose(found).await;
    match wanted.recordings.first() {
        Some(recording) => write((desk.open(recording).await?, size), (head, step), tracks).await,
        None => Ok(RestOwned::default()),
    }
}

/// Writes the changes behind the definitions `head` on `tracks`.
async fn write((mut out, size): (Recording<'_>, Bytes<u64>), (head, step): (Head, Step), mut tracks: Tracks) -> ReadResult<RestOwned> {
    let mut at = head.at();
    let mut changes = Changes::new(head.into_signals(), step, at);
    let mut pause = Pause::Piece;
    while pause != Pause::End {
        if pause == Pause::Piece {
            let (length, is_last) = piece(at, size);
            changes.feed(out.bytes(at.get(), length).await?, is_last);
            at = Bytes::new(at.get() + length);
        }
        pause = changes.read(&mut tracks);
        if let Some(too_long) = changes.counts().too_long {
            return Err(unfit(Place::All, sentence(&too_long.to_string())));
        }
        tracks.write(&mut out).await?;
        out.rest(Some(share_read((changes.at(), size)))).await;
    }
    tracks.write_all(&mut out).await?;
    out.finish().await?;
    Ok(rest::rest(changes.counts()))
}
