//! A file that is read block by block: FST.

use super::found::{self, Said};
use super::{refused, rest};
use crate::counts::Pause;
use crate::fst::{Changes, Failure, File, Head, open};
use crate::keep::Tracks;
use eventfull_reader_module::api::{RequestOwned, RestOwned};
use eventfull_reader_module::tables::JobErrorOwned;
use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
use std::collections::BTreeSet;
use sw_pcap::share_read;
use ww_si::Bytes;

impl File for Desk {
    type Error = JobErrorOwned;

    async fn bytes(&mut self, at: Bytes<u64>, length: Bytes<u64>) -> ReadResult<Vec<u8>> {
        Self::bytes(self, at.get(), length.get()).await
    }
}

impl File for Recording<'_> {
    type Error = JobErrorOwned;

    async fn bytes(&mut self, at: Bytes<u64>, length: Bytes<u64>) -> ReadResult<Vec<u8>> {
        Self::bytes(self, at.get(), length.get()).await
    }
}

/// What the app is told of a `failure`.
fn told(failure: Failure<JobErrorOwned>) -> JobErrorOwned {
    match failure {
        Failure::File(error) => error,
        Failure::Format(error) => refused(&error),
    }
}

/// Reads the file that `request` names, of which the scopes `picks` are taken in.
pub(super) async fn read(picks: BTreeSet<String>, request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let size = Bytes::new(desk.size());
    let head = open(&mut desk, size, picks).await.map_err(told)?;
    let zero = head.zero().map(|zero| {
        format!("The simulation calls the time {zero}, in the steps of the file, its zero. Times here count from the zero of the file.")
    });
    let said = Said {
        signals: head.signals(),
        step: Some(head.step()),
        damaged: head.damaged(),
        notes: zero.into_iter().collect(),
    };
    let (found, tracks) = found::found(&request.file.name, &said)?;
    let wanted = desk.choose(found).await;
    match wanted.recordings.first() {
        Some(recording) => write(desk.open(recording).await?, head, tracks).await,
        None => Ok(RestOwned::default()),
    }
}

/// Writes the changes of the file with this `head` on `tracks`.
async fn write(mut out: Recording<'_>, head: Head, mut tracks: Tracks) -> ReadResult<RestOwned> {
    let mut changes = Changes::new(head);
    loop {
        let pause = changes.read(&mut tracks);
        if let Some(too_long) = changes.counts().too_long {
            return Err(refused(&too_long));
        }
        tracks.write(&mut out).await?;
        out.rest(Some(share_read((changes.at(), changes.size())))).await;
        match pause {
            Pause::End => break,
            Pause::Piece => changes.load(&mut out).await.map_err(told)?,
            Pause::Full => {}
        }
    }
    tracks.write_all(&mut out).await?;
    out.finish().await?;
    Ok(rest::rest(changes.counts()))
}
