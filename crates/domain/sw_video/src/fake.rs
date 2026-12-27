//! A disk a test fills, frames without a film, and sound cards that count who opened them.

use crate::disk::Disk;
use crate::frames::{clip_time, playhead};
use crate::read::{ClipRead, ClipReader};
use crate::sheet::places;
use eventfull_audio_in::RefusalOwned;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_api_types::{PictureAboutOwned, PictureRect, cut_list, cut_text};
use sw_devices::{SoundError, VoiceCard, VoiceOpened, VoiceSource};
use sw_picture_api::video::{ClipFrameOwned, ClipTime, SheetCell, SheetOwned, SheetTimesOwned, VideoError};
use sw_picture_api::{PictureOwned, PictureSize};
use ww_si::{Bytes, Count, Percent};

/// A disk with as much room as a test says.
#[derive(Debug, Default)]
pub struct FakeDisk(AtomicU64);

impl FakeDisk {
    /// With `free` bytes left.
    pub fn new(free: Bytes<u64>) -> Self {
        Self(AtomicU64::new(free.get()))
    }

    /// Leaves `free` bytes from now on.
    pub fn leave(&self, free: Bytes<u64>) {
        self.0.store(free.get(), Ordering::Relaxed);
    }
}

impl Disk for FakeDisk {
    fn free(&self, _folder: &Path) -> Option<Bytes<u64>> {
        Some(Bytes::new(self.0.load(Ordering::Relaxed)))
    }
}

/// Sound cards that each record already, so opening one takes no stream; it counts how often one was opened.
#[derive(Debug, Default)]
pub struct FakeVoices {
    cards: Vec<VoiceCard>,
    opened: AtomicU64,
}

impl FakeVoices {
    /// With `cards`.
    pub fn new(cards: Vec<VoiceCard>) -> Self {
        Self { cards, opened: AtomicU64::new(0) }
    }

    /// How often a card was opened.
    pub fn opened(&self) -> u64 {
        self.opened.load(Ordering::Relaxed)
    }
}

impl VoiceSource for FakeVoices {
    fn cards(&self) -> Vec<VoiceCard> {
        self.cards.clone()
    }

    fn open(&self, key: &str) -> Result<VoiceOpened, SoundError> {
        let is_there = self.cards.iter().any(|card| card.key == key);
        if !is_there {
            return Err(SoundError::Refused(RefusalOwned::NoSuchEndpoint { id: key.to_owned() }));
        }
        self.opened.fetch_add(1, Ordering::Relaxed);
        Ok(VoiceOpened::Recorded)
    }
}

/// Answers every frame with the same few bytes, at the times the real reader finds.
#[derive(Debug, Clone, Copy, Default)]
pub struct FakeReader;

/// The height of a frame on a fake sheet.
const CELL_HEIGHT: u16 = 10;

fn picture(clip: &ClipRead, [width, height]: [u16; 2], scale: Percent<u8>) -> PictureOwned {
    let png = vec![7; 4];
    PictureOwned {
        size: PictureSize {
            width: width.into(),
            height: height.into(),
            scale,
            length: Bytes::new(4),
        },
        about: PictureAboutOwned {
            title: cut_text(&clip.info.title),
            widgets: cut_list([]),
            widgets_left_out: Count::new(0),
            timelines: cut_list([]),
            blanked: cut_list([]),
        },
        png: cut_list(png),
    }
}

impl ClipReader for FakeReader {
    fn frame(&self, clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError> {
        let at = clip_time(clip, at)?;
        Ok(ClipFrameOwned {
            at,
            playhead: playhead(clip, at),
            picture: picture(clip, clip.info.size, scale),
        })
    }

    fn sheet(&self, clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError> {
        let places = places(clip, times)?;
        let height = CELL_HEIGHT * u16::try_from(places.len()).unwrap_or(u16::MAX / CELL_HEIGHT);
        let cells = places.into_iter().zip((0..).step_by(usize::from(CELL_HEIGHT))).map(|(at, y)| SheetCell {
            at,
            playhead: playhead(clip, at),
            rect: PictureRect { x: 0, y, width, height: CELL_HEIGHT },
        });
        Ok(SheetOwned {
            cells: cut_list(cells),
            picture: picture(clip, [width, height], Percent::new(100)),
        })
    }
}
