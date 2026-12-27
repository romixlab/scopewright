//! Frames of a clip that is ready, read out of its file.

use crate::{frames, sheet};
use eventfull_export_video::Movie;
use png::{BitDepth, ColorType, Encoder};
use std::fs::File;
use std::path::PathBuf;
use sw_api_types::{PictureAboutOwned, cut_list, cut_text};
use sw_picture_api::video::{ClipFrameOwned, ClipInfoOwned, ClipTime, SheetOwned, SheetTimesOwned, VideoError};
use sw_picture_api::{PICTURE_BYTES_MAX, PictureOwned, PictureSize};
use ww_si::{Bytes, Count, Percent};

/// A clip to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRead {
    /// Its film.
    pub file: PathBuf,
    /// What is known of it: its title heads the pictures, its stretches find a session time.
    pub info: ClipInfoOwned,
}

/// Reads frames of films. It waits for the disk and decodes, so it runs on a thread that serves no calls.
pub trait ClipReader: Send + Sync {
    /// The frame of `clip` at a time, at `scale` of its size.
    ///
    /// # Errors
    ///
    /// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
    fn frame(&self, clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError>;

    /// The frames of `clip` at `times` on one picture `width` pixels wide.
    ///
    /// # Errors
    ///
    /// As [ClipReader::frame].
    fn sheet(&self, clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError>;
}

/// Reads the films on the disk.
#[derive(Debug, Clone, Copy, Default)]
pub struct FileReader;

impl ClipReader for FileReader {
    fn frame(&self, clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError> {
        frames::frame(clip, at, scale)
    }

    fn sheet(&self, clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError> {
        sheet::sheet(clip, times, width)
    }
}

/// Why a film gives no picture. The caller is told [VideoError::NotWritten], the log the cause.
#[derive(Debug)]
pub(crate) enum Unread {
    /// Its file does not open.
    File(std::io::Error),
    /// Its file is damaged, or no film.
    Film(eventfull_export_video::VideoError),
    /// The font of the times does not read.
    Font(skrifa::raw::ReadError),
    /// The picture was not packed.
    Pack(png::EncodingError),
    /// The picture has no room for the frames.
    NoRoom,
}

impl core::fmt::Display for Unread {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(error) => write!(f, "the file does not open: {error}"),
            Self::Film(error) => write!(f, "{error}"),
            Self::Font(error) => write!(f, "the font does not read: {error}"),
            Self::Pack(error) => write!(f, "the picture was not packed: {error}"),
            Self::NoRoom => f.write_str("the picture has no room for the frames"),
        }
    }
}

impl core::error::Error for Unread {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Film(error) => Some(error),
            Self::Font(error) => Some(error),
            Self::Pack(error) => Some(error),
            Self::NoRoom => None,
        }
    }
}

/// The answer to a caller whose film was not read; the log says `why`, which names no file.
pub(crate) fn not_read(why: &Unread) -> VideoError {
    let why = cut_text::<96>(&why.to_string());
    logweaver_marks::warn!(name: "video.unread", "a film was not read: {why}", why: str = why.as_str());
    VideoError::NotWritten
}

/// The film of `clip`, its index read.
pub(crate) fn open(clip: &ClipRead) -> Result<Movie<File>, Unread> {
    let file = File::open(&clip.file).map_err(Unread::File)?;
    Movie::open(file).map_err(Unread::Film)
}

/// Pixels of red, green and blue, row by row from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pixels {
    /// How many there are from left to right and from top to bottom.
    pub(crate) size: [usize; 2],
    /// Each of them.
    pub(crate) rgb: Vec<[u8; 3]>,
}

impl Pixels {
    /// All of one colour.
    pub(crate) fn plain(size: [usize; 2], colour: [u8; 3]) -> Self {
        let [width, height] = size;
        Self { size, rgb: vec![colour; width * height] }
    }

    /// Those of rows of RGBA without gaps; a film has no transparency.
    pub(crate) fn opaque(size: [u32; 2], rgba: &[u8]) -> Self {
        Self {
            size: size.map(|side| side as usize),
            rgb: rgba.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect(),
        }
    }

    /// The same picture in `size` pixels, no side longer than it is: each pixel is the mean of what it covers.
    pub(crate) fn scaled(&self, size: [usize; 2]) -> Self {
        if size == self.size {
            return self.clone();
        }
        let [from_width, from_height] = self.size;
        let [width, height] = size;
        let columns = shares(from_width, width);
        let mut narrow = Vec::with_capacity(width * from_height);
        for row in self.rgb.chunks_exact(from_width.max(1)) {
            narrow.extend(columns.iter().map(|share| share.mean(row)));
        }
        let mut rgb = Vec::with_capacity(width * height);
        for share in shares(from_height, height) {
            let rows = narrow.chunks_exact(width.max(1)).skip(share.first).zip(&share.weights);
            let mut sums = vec![[0_u32; 3]; width];
            for (row, weight) in rows {
                for (sum, pixel) in sums.iter_mut().zip(row) {
                    add(sum, *pixel, *weight);
                }
            }
            rgb.extend(sums.into_iter().map(|sum| share.divided(sum)));
        }
        Self { size, rgb }
    }

    /// Puts `other` on it with its top left corner at `left` and `top`; what reaches past an edge is left out.
    pub(crate) fn put(&mut self, other: &Self, [left, top]: [usize; 2]) {
        let rows = self.rgb.chunks_exact_mut(self.size[0].max(1)).skip(top);
        for (row, from) in rows.zip(other.rgb.chunks_exact(other.size[0].max(1))) {
            for (pixel, from) in row.iter_mut().skip(left).zip(from) {
                *pixel = *from;
            }
        }
    }

    /// These pixels as a PNG, `None` where it is longer than a picture may be.
    pub(crate) fn png(&self) -> Result<Option<Vec<u8>>, Unread> {
        let [width, height] = self.size.map(|side| side as u32);
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, width, height);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(Unread::Pack)?;
        writer.write_image_data(self.rgb.as_flattened()).map_err(Unread::Pack)?;
        writer.finish().map_err(Unread::Pack)?;
        Ok((bytes.len() <= PICTURE_BYTES_MAX).then_some(bytes))
    }
}

/// The picture of `size` that `png` holds, of `clip`, whose frames on it are at `scale`. Its lists stay empty.
pub(crate) fn picture(clip: &ClipRead, size: [usize; 2], scale: Percent<u8>, png: Vec<u8>) -> PictureOwned {
    let [width, height] = size.map(|side| side as u32);
    PictureOwned {
        size: PictureSize { width, height, scale, length: Bytes::new(png.len() as u32) },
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

/// How large `width` is against the width `of` a film, 1 to 100 %.
// spirit-level: allow(exact-units-bounds) it fills a field of the contract, a plain `Percent<u8>`
pub(crate) fn percent(width: usize, of: usize) -> Percent<u8> {
    Percent::new(((width * 100 + of / 2) / of.max(1)).clamp(1, 100) as u8)
}

/// The pixels of a longer side that one pixel of a shorter side covers.
struct Share {
    /// The first of them.
    first: usize,
    /// How much of each is covered, from the first on.
    weights: Vec<u32>,
    /// The sum of the weights.
    whole: u32,
}

impl Share {
    /// The mean of the covered pixels of `row`.
    fn mean(&self, row: &[[u8; 3]]) -> [u8; 3] {
        let mut sum = [0; 3];
        for (pixel, weight) in row.iter().skip(self.first).zip(&self.weights) {
            add(&mut sum, *pixel, *weight);
        }
        self.divided(sum)
    }

    fn divided(&self, sum: [u32; 3]) -> [u8; 3] {
        sum.map(|sum| ((sum + self.whole / 2) / self.whole.max(1)).min(255) as u8)
    }
}

/// Adds `weight` times `pixel` to `sum`. A side has at most 4096 pixels, so a sum stays far below its limit.
fn add(sum: &mut [u32; 3], pixel: [u8; 3], weight: u32) {
    for (sum, value) in sum.iter_mut().zip(pixel) {
        *sum += weight * u32::from(value);
    }
}

/// What each pixel of a side of `to` covers of a side of `from`, counted in parts of which a pixel of `from` has `to`.
fn shares(from: usize, to: usize) -> Vec<Share> {
    let share = |at: usize| {
        let (start, end) = (at * from, (at + 1) * from);
        let first = start / to;
        let covered = |pixel: usize| (end.min((pixel + 1) * to) - start.max(pixel * to)) as u32;
        Share {
            first,
            weights: (first..end.div_ceil(to)).map(covered).collect(),
            whole: from as u32,
        }
    };
    (0..to).map(share).collect()
}

#[cfg(test)]
mod tests {
    use super::{Pixels, percent};
    use ww_si::Percent;

    #[test]
    fn a_smaller_picture_holds_the_mean_of_what_each_pixel_covers() {
        let row = Pixels { size: [3, 1], rgb: vec![[0, 0, 0], [90, 30, 0], [30, 90, 255]] };
        // each of the two covers a whole pixel and half of the middle one
        assert_eq!(row.scaled([2, 1]).rgb, [[30, 10, 0], [50, 70, 170]]);
        let column = Pixels { size: [1, 3], rgb: row.rgb.clone() };
        assert_eq!(column.scaled([1, 2]).rgb, [[30, 10, 0], [50, 70, 170]]);
        assert_eq!(row.scaled([3, 1]), row);
        assert_eq!(Pixels::plain([1920, 1080], [200, 100, 50]).scaled([7, 5]), Pixels::plain([7, 5], [200, 100, 50]));
    }

    #[test]
    fn what_reaches_past_an_edge_is_left_out() {
        let mut picture = Pixels::plain([3, 2], [0; 3]);
        picture.put(&Pixels::plain([2, 2], [9; 3]), [2, 1]);
        picture.put(&Pixels::plain([2, 2], [9; 3]), [7, 7]);
        assert_eq!(picture.rgb, [[0; 3], [0; 3], [0; 3], [0; 3], [0; 3], [9; 3]]);
    }

    #[test]
    fn a_scale_is_told_in_whole_percent() {
        assert_eq!(percent(480, 1920), Percent::new(25));
        assert_eq!(percent(1, 4096), Percent::new(1), "never nothing");
    }
}
