//! A file that is read from its start to its end: VCD and GHW.

use super::found::{self, Said};
use super::{refused, rest};
use crate::counts::{Counts, Pause};
use crate::keep::{Finest, Keep, Tracks};
use crate::{ghw, vcd};
use core::fmt;
use eventfull_reader_module::api::{RequestOwned, RestOwned};
use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
use sw_pcap::share_read;
use ww_si::Bytes;

/// Bytes of the file that are read at once.
const PIECE: Bytes<u64> = Bytes::new(256 << 10);

/// Reads the definitions of a format.
pub(super) trait Definitions: Send {
    type Error: fmt::Display;
    type Values: Values;

    /// Reads the next `piece`, the last one where `is_last`. Whether the definitions are whole.
    fn feed(&mut self, piece: Vec<u8>, is_last: bool) -> Result<bool, Self::Error>;

    /// What they say.
    fn said(&self) -> Said<'_>;

    /// Where they end.
    fn at(&self) -> Bytes<u64>;

    /// The values, to be read once before the recording, where only they tell whether a change lies between two nanoseconds.
    fn scout(&self) -> Option<Self::Values>;

    /// Ends the definitions. `is_fine`: whether the scout found a change between two nanoseconds.
    fn settle(&mut self, is_fine: bool);

    /// Goes on with the values behind them.
    fn into_values(self) -> Self::Values;
}

/// Reads the values of a format.
pub(super) trait Values: Send {
    fn feed(&mut self, piece: Vec<u8>, is_last: bool);
    fn read(&mut self, keep: &mut impl Keep) -> Pause;
    fn at(&self) -> Bytes<u64>;
    fn counts(&self) -> &Counts;
}

impl Definitions for vcd::Head {
    type Error = vcd::HeadError;
    type Values = vcd::Changes;

    fn feed(&mut self, piece: Vec<u8>, is_last: bool) -> Result<bool, Self::Error> {
        self.feed(piece, is_last)
    }

    fn said(&self) -> Said<'_> {
        Said {
            signals: self.signals(),
            step: self.step(),
            damaged: self.damaged(),
            notes: Vec::new(),
        }
    }

    fn at(&self) -> Bytes<u64> {
        self.at()
    }

    fn scout(&self) -> Option<Self::Values> {
        None
    }

    /// The file says its step, so nothing is left to settle.
    fn settle(&mut self, _is_fine: bool) {}

    fn into_values(self) -> Self::Values {
        let (at, step) = (self.at(), self.step().unwrap_or_default());
        vcd::Changes::new(self.into_signals(), step, at)
    }
}

impl Values for vcd::Changes {
    fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        self.feed(piece, is_last);
    }

    fn read(&mut self, keep: &mut impl Keep) -> Pause {
        self.read(keep)
    }

    fn at(&self) -> Bytes<u64> {
        self.at()
    }

    fn counts(&self) -> &Counts {
        self.counts()
    }
}

impl Definitions for ghw::Head {
    type Error = ghw::HeadError;
    type Values = ghw::Changes;

    fn feed(&mut self, piece: Vec<u8>, is_last: bool) -> Result<bool, Self::Error> {
        self.feed(piece, is_last)
    }

    fn said(&self) -> Said<'_> {
        Said {
            signals: self.signals(),
            step: Some(self.grain()),
            damaged: self.damaged(),
            notes: Vec::new(),
        }
    }

    fn at(&self) -> Bytes<u64> {
        self.at()
    }

    /// Every file counts femtoseconds, and most simulations change at whole nanoseconds.
    fn scout(&self) -> Option<Self::Values> {
        Some(ghw::Changes::new(self.clone()))
    }

    fn settle(&mut self, is_fine: bool) {
        self.settle(is_fine);
    }

    fn into_values(self) -> Self::Values {
        ghw::Changes::new(self)
    }
}

impl Values for ghw::Changes {
    fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        self.feed(piece, is_last);
    }

    fn read(&mut self, keep: &mut impl Keep) -> Pause {
        self.read(keep)
    }

    fn at(&self) -> Bytes<u64> {
        self.at()
    }

    fn counts(&self) -> &Counts {
        self.counts()
    }
}

/// How much is read at the byte `at` of a file of `size` bytes, and whether the file ends with it.
fn piece(at: Bytes<u64>, size: Bytes<u64>) -> (u64, bool) {
    let left = size.get().saturating_sub(at.get());
    (left.min(PIECE.get()), left <= PIECE.get())
}

/// Reads the file that `request` names, whose definitions `head` reads.
pub(super) async fn read<D: Definitions>(mut head: D, request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let size = Bytes::new(desk.size());
    let mut at = Bytes::new(0);
    loop {
        let (length, is_last) = piece(at, size);
        let bytes = desk.bytes(at.get(), length).await?;
        if head.feed(bytes, is_last).map_err(|error| refused(&error))? {
            break;
        }
        at = Bytes::new(at.get() + length);
        desk.rest(None).await;
    }
    if let Some(values) = head.scout() {
        let is_fine = is_fine((&mut desk, size), head.at(), values).await?;
        head.settle(is_fine);
    }
    let (found, tracks) = found::found(&request.file.name, &head.said())?;
    let wanted = desk.choose(found).await;
    match wanted.recordings.first() {
        Some(recording) => write((desk.open(recording).await?, size), head, tracks).await,
        None => Ok(RestOwned::default()),
    }
}

/// Whether one of the `values`, which begin at the byte `at`, lies between two nanoseconds. It reads up to the first that
/// does.
async fn is_fine((desk, size): (&mut Desk, Bytes<u64>), mut at: Bytes<u64>, mut values: impl Values) -> ReadResult<bool> {
    let mut finest = Finest::default();
    let mut pause = Pause::Piece;
    while pause == Pause::Piece {
        let (length, is_last) = piece(at, size);
        values.feed(desk.bytes(at.get(), length).await?, is_last);
        at = Bytes::new(at.get() + length);
        pause = values.read(&mut finest);
        desk.rest(Some(share_read((values.at(), size)))).await;
    }
    Ok(finest.is_fine())
}

/// Writes the values behind the definitions `head` on `tracks`.
async fn write<D: Definitions>((mut out, size): (Recording<'_>, Bytes<u64>), head: D, mut tracks: Tracks) -> ReadResult<RestOwned> {
    let mut at = head.at();
    let mut values = head.into_values();
    let mut pause = Pause::Piece;
    while pause != Pause::End {
        if pause == Pause::Piece {
            let (length, is_last) = piece(at, size);
            values.feed(out.bytes(at.get(), length).await?, is_last);
            at = Bytes::new(at.get() + length);
        }
        pause = values.read(&mut tracks);
        if let Some(too_long) = values.counts().too_long {
            return Err(refused(&too_long));
        }
        tracks.write(&mut out).await?;
        out.rest(Some(share_read((values.at(), size)))).await;
    }
    tracks.write_all(&mut out).await?;
    out.finish().await?;
    Ok(rest::rest(values.counts()))
}
