//! The reader behind the contract a reader module has (FILE-28).
//!
//! A file is one recording. Its clock counts nanoseconds from the earliest message. A topic is a group of tracks, one for
//! each number and state of its messages: `imu.acceleration.x`. A topic of log lines or CAN frames is one track.
//!
//! The file is read twice in pieces: first for the topics, the values they have and the earliest time, then for the items.
//! The items of a track are in the order of their times: one behind a later one stands where that does, and is counted.

mod board;
mod can;
mod items;
mod log;
mod rest;
mod topic;
mod track;

use crate::MCAP_EXTENSIONS;
use crate::container::{MAGIC, Reader as Container};
use board::Board;
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, SignatureOwned, Sure};
use eventfull_reader_module::tables::Place;
use eventfull_reader_module::{Desk, Module, Reader, Recording, Result as ReadResult, Work, unfit};
use sw_pcap::share_read;
pub use track::{FrameItems, FrameItemsOwned};
use ww_si::Bytes;

/// The id of the reader.
pub const MCAP: &str = "mcap";

/// Bytes of items of a track that are written at once.
const PIECE: Bytes<u64> = Bytes::new(64 << 10);
/// As many as there are.
const ANY: Bytes<u64> = Bytes::new(1);
/// Bytes of messages after which the items of every track are written: a message may be small and its items many.
const WAITING_MAX: Bytes<u64> = Bytes::new(4 << 20);

/// `module` with the reader of MCAP files.
pub fn add(module: Module) -> Module {
    module.reader(Mcap)
}

/// Reads MCAP files.
struct Mcap;

impl Reader for Mcap {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: MCAP.to_owned(),
            label: "MCAP recording".to_owned(),
            about: "Reads the numbers, states, log lines and CAN frames of MCAP files, written in protobuf, JSON or by ROS 2.".to_owned(),
            extensions: MCAP_EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            signatures: vec![SignatureOwned { at: 0, bytes: MAGIC.to_vec() }],
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        file.head.starts_with(&MAGIC).then(|| (Sure::Sure, "The file begins as MCAP files do.".to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(read(request, desk))
    }
}

async fn read(request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let size = Bytes::new(desk.size());
    let mut file = Container::new(size);
    let mut board = Board::default();
    while let Some(part) = file.lacks() {
        let batch = file.feed(desk.bytes(part.start, part.end - part.start).await?);
        for message in batch.messages() {
            board.find(&message, &file);
        }
        desk.rest(None).await;
    }
    if board.is_empty() {
        return Err(unfit(Place::All, rest::nothing(&file, &board)));
    }
    board.number();
    let wanted = desk.choose(track::found(&request.file.name, &board)).await;
    match wanted.recordings.first() {
        Some(recording) => write(desk.open(recording).await?, Container::new(size), board).await,
        None => Ok(RestOwned::default()),
    }
}

/// Writes the messages of `file` on the tracks of `board`.
async fn write(mut out: Recording<'_>, mut file: Container, mut board: Board) -> ReadResult<RestOwned> {
    while let Some(part) = file.lacks() {
        let batch = file.feed(out.bytes(part.start, part.end - part.start).await?);
        for message in batch.messages() {
            board.put(&message);
            if board.waiting() >= WAITING_MAX {
                flush(&mut out, &mut board, ANY).await?;
            }
        }
        flush(&mut out, &mut board, PIECE).await?;
        out.rest(Some(share_read(file.read()))).await;
    }
    board.close();
    flush(&mut out, &mut board, ANY).await?;
    out.finish().await?;
    Ok(rest::rest(&file, &board))
}

/// Writes the items of each track that has at least `bytes_min` of them.
async fn flush(out: &mut Recording<'_>, board: &mut Board, bytes_min: Bytes<u64>) -> ReadResult<()> {
    for (number, piece) in board.take(bytes_min) {
        out.item_columns(number, piece).await?;
    }
    Ok(())
}
