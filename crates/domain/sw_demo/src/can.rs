//! Scene 5's frames: a CAN bus at 500 kbit/s whose frames per identifier draw the wordmark (PLAT-61).
//!
//! The word is cut into [ROWS] rows of [COLUMNS] columns, a column [COLUMN] of the bus's time. Each row owns
//! [IDS_A_ROW] identifiers from [ID_FIRST], the top row the lowest, as a list of identifiers reads: the filter lanes,
//! lowest on top, and a heat map of frames per identifier whose axis falls draw the word upright. A cell's frames come
//! in its column, as many as the wordmark covers of the cell, spread over the column with those of the other rows;
//! each frame's 8 data bytes are the letter it draws, in ASCII.

use crate::outline::CONTOURS;
use crate::wordmark::{self, points};
use sw_can::wire::frame_time;
use sw_capture::Tick;
use ww_api::prelude::{MaxLen, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::prefix::One;
use ww_si::units::{Baud, Event};
use ww_si::{Count, Fixed, Micros, Nanos};

/// The bus's bit rate.
pub(crate) const RATE: Fixed<Baud, One, u32> = Fixed::new(500_000);

/// Rows of the word, each [IDS_A_ROW] identifiers: the heat map's bins.
pub(crate) const ROWS: u16 = 32;

/// Columns of the word, each [COLUMN] long: the heat map's windows.
pub(crate) const COLUMNS: u16 = 120;

/// How long a column of the word takes on the bus.
pub(crate) const COLUMN: Nanos<i64> = Nanos::new(50_000_000);

/// How long the frames record: every column, 6 s.
pub(crate) const RECORDING: Micros<u32> = Micros::new((COLUMNS as i64 * COLUMN.get() / 1_000) as u32);

/// The lowest identifier a frame carries: the top row's first.
pub(crate) const ID_FIRST: u16 = 0x100;

/// Identifiers of a row, taken in turn by its frames.
pub(crate) const IDS_A_ROW: u16 = 4;

/// Frames of a cell the wordmark covers whole, in its column.
const CELL_FRAMES_MAX: Count<Event, u16> = Count::new(9);

/// The word whose letters the frames carry, as the wordmark writes it.
const WORD: &[u8; 11] = b"Scopewright";

/// The letter of [WORD] each of the wordmark's contours belongs to: the o, p, e, i, g and h have two.
const LETTER_OF_CONTOUR: [usize; 14] = [0, 1, 2, 2, 3, 4, 5, 6, 7, 7, 8, 9, 9, 10];

const _: () = assert!(
    ID_FIRST as u32 + ROWS as u32 * IDS_A_ROW as u32 <= 0x800,
    "the identifiers fit a standard frame's 11 bits"
);

/// A frame on the bus: its start of frame, its end, and its item as the frame track holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    /// Its start of frame on the scene's clock.
    pub(crate) start: Tick,
    /// The end of its end of frame.
    pub(crate) end: Tick,
    /// The [RxFrameOwned] it is, encoded.
    pub(crate) item: Vec<u8>,
}

/// The frames that draw the word, by their start: none overlaps the next, as on a bus.
pub(crate) fn frames() -> Vec<Frame> {
    let image = wordmark::coverage(COLUMNS, ROWS);
    let mut frames = Vec::new();
    let mut order = Vec::new();
    for column in 0..COLUMNS {
        let letter = letter_at(column);
        let cells = (0..ROWS).map(|row| cell_frames(image[usize::from(row) * usize::from(COLUMNS) + usize::from(column)]));
        let counts: Vec<u16> = cells.map(|count| count.get()).collect();
        order.clear();
        for turn in 0..CELL_FRAMES_MAX.get() {
            order.extend((0..ROWS).filter(|&row| counts[usize::from(row)] > turn).map(|row| (row, turn)));
        }
        let column_start = i64::from(column) * COLUMN.get();
        let spacing = COLUMN.get() / i64::try_from(order.len().max(1)).expect("a column's frames fit an i64");
        for (at, &(row, turn)) in (0_i64..).zip(&order) {
            let start = column_start + at * spacing;
            frames.push(frame(Tick(start), id_of(row, turn), letter));
        }
    }
    frames
}

/// The frame starting at `start` with identifier `id`, its data the letter `letter` 8 times.
fn frame(start: Tick, id: u16, letter: u8) -> Frame {
    let frame = FrameOwned {
        id: CanId::Standard(U11::new(id).expect("the identifiers fit 11 bits")),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![letter; 8]).expect("8 bytes fit a frame"),
    };
    let time = frame_time(&frame, RATE).expect("a classic frame at a bit rate takes a time");
    let item = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("a frame of 8 bytes encodes");
    Frame { start, end: Tick(start.0 + time.get()), item }
}

/// The identifier of the frame of turn `turn` of row `row`, the top row 0 and the lowest identifiers: the row's
/// identifiers in turn.
fn id_of(row: u16, turn: u16) -> u16 {
    ID_FIRST + row * IDS_A_ROW + turn % IDS_A_ROW
}

/// The frames of a cell the wordmark covers `coverage` of, 0 to 1.
fn cell_frames(coverage: f32) -> Count<Event, u16> {
    // Coverage lies between 0 and 1, so the frames between 0 and CELL_FRAMES_MAX.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share of a few frames, rounded"
    )]
    let frames = (coverage.clamp(0.0, 1.0) * f32::from(CELL_FRAMES_MAX.get())).round() as u16;
    Count::new(frames)
}

/// The letter of [WORD] column `column` of the word draws: the one whose contours reach nearest its middle.
fn letter_at(column: u16) -> u8 {
    let [left, right, _, _] = wordmark::bounds();
    let x = left + (f32::from(column) + 0.5) / f32::from(COLUMNS) * (right - left);
    let distance = |contour: &[i16]| {
        let (low, high) = points(contour).fold((f32::MAX, f32::MIN), |(low, high), [px, _]| (low.min(px), high.max(px)));
        (low - x).max(x - high).max(0.0)
    };
    let nearest = CONTOURS.iter().zip(LETTER_OF_CONTOUR).min_by(|a, b| distance(a.0).total_cmp(&distance(b.0)));
    nearest.map_or(WORD[0], |(_, letter)| WORD[letter])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

    #[test]
    fn about_ten_thousand_frames_draw_the_word_one_after_another() {
        let frames = frames();
        assert!((9_000..=11_000).contains(&frames.len()), "about 10 000 frames: {}", frames.len());
        assert!(frames.windows(2).all(|pair| pair[0].end <= pair[1].start), "no frame overlaps the next");
        let last = frames.last().expect("frames");
        assert!(last.end.0 <= i64::from(RECORDING.get()) * 1_000, "the last ends within the recording");
        let within = |frame: &Frame| frame.start.0 / COLUMN.get() == (frame.end.0 - 1) / COLUMN.get();
        assert!(frames.iter().all(within), "each frame ends in its column, so a window counts it where it draws");
    }

    #[test]
    fn a_frame_carries_its_rows_identifier_and_the_letter_it_draws() {
        assert_eq!(
            (id_of(0, 0), id_of(ROWS - 1, 0), id_of(ROWS - 1, 5)),
            (0x100, 0x17C, 0x17D),
            "the top row the lowest"
        );
        let frames = frames();
        for frame in [&frames[0], &frames[frames.len() / 2], &frames[frames.len() - 1]] {
            let rx = RxFrameOwned::from_ww_bytes_owned(&frame.item).expect("the item decodes");
            let CanId::Standard(id) = rx.frame.id else {
                panic!("a standard frame")
            };
            assert!((0x100..0x180).contains(&id.value()), "{id:?}");
            assert_eq!(rx.frame.data.len(), 8);
            assert!(rx.frame.data.iter().all(|&b| WORD.contains(&b)), "the letter of the word: {:?}", rx.frame.data);
        }
        assert_eq!((letter_at(0), letter_at(COLUMNS - 1)), (b'S', b't'), "the word's first and last letters");
    }
}
