//! The picture of a comment on an area (TL-364): made small enough to keep, and read back to show.
//!
//! A project may come from anywhere, so its pictures are untrusted: the size a PNG claims is checked before a pixel of
//! it is read.

use png::{BitDepth, ColorType, Decoder, Encoder, Limits, Transformations};
use std::io::Cursor;

/// Most pixels of a picture: past it nothing is read. A window of 4K has 8.3 million.
const PIXELS_MAX: usize = 16 << 20;
/// Most bytes the PNG decoder may take for itself.
const DECODER_BYTES_MAX: usize = 64 << 20;
/// Most times a picture is made smaller before it is given up.
const STEPS_MAX: usize = 8;

/// The pixels of a comment's picture.
#[derive(Clone, PartialEq, Eq)]
pub struct AreaPixels {
    /// How many there are from left to right and from top to bottom.
    pub size: [usize; 2],
    /// Red, green and blue of each, row by row from the top.
    pub rgb: Vec<u8>,
}

impl std::fmt::Debug for AreaPixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AreaPixels").field("size", &self.size).finish_non_exhaustive()
    }
}

/// Why a picture was not read or not made smaller.
#[derive(Debug)]
pub(super) enum PixelsError {
    /// It is no PNG that reads.
    Read(png::DecodingError),
    /// The smaller one does not encode.
    Write(png::EncodingError),
    /// It has more than [PIXELS_MAX], or none.
    Size,
    /// It has other channels than red, green, blue and alpha.
    Channels,
    /// It stays above the bytes it may have.
    TooBig,
}

impl std::fmt::Display for PixelsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Read(_) => "the picture does not read",
            Self::Write(_) => "the smaller picture does not encode",
            Self::Size => "the picture is empty or has too many pixels",
            Self::Channels => "the picture is not in red, green and blue",
            Self::TooBig => "the picture stays too big",
        })
    }
}

impl std::error::Error for PixelsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::Write(error) => Some(error),
            Self::Size | Self::Channels | Self::TooBig => None,
        }
    }
}

/// The picture `png` in at most `bytes_max` bytes, made smaller until it fits.
pub(super) fn fitted(png: &[u8], bytes_max: usize) -> Result<Vec<u8>, PixelsError> {
    if png.len() <= bytes_max {
        return Ok(png.to_vec());
    }
    let mut pixels = read(png)?;
    let mut length = png.len();
    for _ in 0..STEPS_MAX {
        pixels = pixels.smaller(length, bytes_max);
        let bytes = pixels.png()?;
        if bytes.len() <= bytes_max {
            return Ok(bytes);
        }
        length = bytes.len();
    }
    Err(PixelsError::TooBig)
}

/// The pixels of `png`.
pub(super) fn read(png: &[u8]) -> Result<AreaPixels, PixelsError> {
    let mut decoder = Decoder::new_with_limits(Cursor::new(png), Limits { bytes: DECODER_BYTES_MAX });
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let (width, height) = decoder.read_header_info().map_err(PixelsError::Read)?.size();
    let side = |n: u32| usize::try_from(n).map_err(|_| PixelsError::Size);
    let size = [side(width)?, side(height)?];
    let count = size[0].checked_mul(size[1]).filter(|count| (1..=PIXELS_MAX).contains(count));
    let count = count.ok_or(PixelsError::Size)?;
    let mut reader = decoder.read_info().map_err(PixelsError::Read)?;
    let mut bytes = vec![0; reader.output_buffer_size().ok_or(PixelsError::Size)?];
    let frame = reader.next_frame(&mut bytes).map_err(PixelsError::Read)?;
    bytes.truncate(frame.buffer_size());
    let rgb = match frame.color_type {
        ColorType::Rgb => bytes,
        ColorType::Rgba => bytes.chunks_exact(4).flat_map(|pixel| pixel.iter().copied().take(3)).collect(),
        ColorType::Grayscale | ColorType::GrayscaleAlpha | ColorType::Indexed => return Err(PixelsError::Channels),
    };
    if rgb.len() == count * 3 {
        Ok(AreaPixels { size, rgb })
    } else {
        Err(PixelsError::Size)
    }
}

impl AreaPixels {
    /// These pixels as a PNG.
    fn png(&self) -> Result<Vec<u8>, PixelsError> {
        let side = |n: usize| u32::try_from(n).map_err(|_| PixelsError::Size);
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, side(self.size[0])?, side(self.size[1])?);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(PixelsError::Write)?;
        writer.write_image_data(&self.rgb).map_err(PixelsError::Write)?;
        writer.finish().map_err(PixelsError::Write)?;
        Ok(bytes)
    }

    /// The picture with as many pixels fewer as takes a PNG of `length` bytes to nine tenths of `bytes_max`: a tenth of
    /// each side at least, nine tenths at most.
    fn smaller(&self, length: usize, bytes_max: usize) -> Self {
        // in thousandths, so that no float comes in
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let share = (wide(bytes_max).saturating_mul(900_000) / wide(length.max(1))).isqrt().clamp(100, 900);
        let share = usize::try_from(share).unwrap_or(100);
        self.scaled(self.size.map(|side| (side * share / 1000).max(1)))
    }

    /// The picture with no side above `side_max` pixels, its shape kept as far as whole pixels allow.
    pub(super) fn within(self, side_max: usize) -> Self {
        let longest = self.size[0].max(self.size[1]);
        if longest <= side_max {
            return self;
        }
        self.scaled(self.size.map(|side| (side * side_max / longest).max(1)))
    }

    /// The picture in `size` pixels, no side longer than it is.
    fn scaled(&self, size: [usize; 2]) -> Self {
        let mut rgb = Vec::with_capacity(size[0] * size[1] * 3);
        for y in 0..size[1] {
            for x in 0..size[0] {
                rgb.extend(self.mean(covered(x, size[0], self.size[0]), covered(y, size[1], self.size[1])));
            }
        }
        Self { size, rgb }
    }

    /// The mean of the pixels in `columns` of `rows`.
    fn mean(&self, columns: std::ops::Range<usize>, rows: std::ops::Range<usize>) -> [u8; 3] {
        let count = columns.len() * rows.len();
        let mut sum = [0_usize; 3];
        for y in rows {
            let row = y * self.size[0] * 3;
            for pixel in self.rgb[row + columns.start * 3..row + columns.end * 3].chunks_exact(3) {
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += usize::from(*value);
                }
            }
        }
        sum.map(|sum| u8::try_from(sum / count.max(1)).unwrap_or(u8::MAX))
    }
}

/// The pixels of a side of `from` that pixel `at` of a side of `to` stands for, one at least.
fn covered(at: usize, to: usize, from: usize) -> std::ops::Range<usize> {
    let start = at * from / to;
    start..((at + 1) * from / to).max(start + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose pixels follow no pattern, so its PNG is as long as they are.
    fn noise(size: [usize; 2]) -> AreaPixels {
        let mut state = 1_u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        };
        AreaPixels { size, rgb: (0..size[0] * size[1] * 3).map(|_| next()).collect() }
    }

    #[test]
    fn a_picture_that_fits_is_kept_as_it_is() {
        let png = noise([8, 4]).png().expect("it encodes");
        assert_eq!(fitted(&png, png.len()).expect("it fits"), png);
        assert_eq!(read(&png).expect("it reads"), noise([8, 4]));
    }

    #[test]
    fn a_picture_too_big_is_made_smaller_until_it_fits() {
        let png = noise([200, 100]).png().expect("it encodes");
        let small = fitted(&png, 10_000).expect("it is made smaller");
        assert!(small.len() <= 10_000);
        let [width, height] = read(&small).expect("it reads").size;
        assert!(width < 200 && width > 20, "{width} wide");
        assert!(width.abs_diff(height * 2) <= 2, "its shape stays: {width} by {height}");
    }

    #[test]
    fn a_picture_made_smaller_keeps_its_colour() {
        let plain = AreaPixels { size: [40, 20], rgb: [200, 100, 50].repeat(800) };
        let small = plain.smaller(1000, 250);
        assert!(small.size[0] < 40);
        assert!(small.rgb.chunks_exact(3).all(|pixel| pixel == [200, 100, 50]));
    }

    #[test]
    fn a_picture_with_a_long_side_is_scaled_to_the_limit() {
        let long = noise([400, 20]);
        assert_eq!(long.clone().within(400), long, "one at the limit stays as it is");
        assert_eq!(long.within(100).size, [100, 5]);
        let line = noise([1, 400]).within(100);
        assert_eq!((line.size, line.rgb.len()), ([1, 100], 300), "a side never goes to nothing");
    }

    #[test]
    fn bytes_that_are_no_picture_are_refused() {
        assert!(matches!(read(b"no picture"), Err(PixelsError::Read(_))));
        assert!(matches!(fitted(&[0; 20], 10), Err(PixelsError::Read(_))));
    }

    #[test]
    fn a_picture_that_claims_too_many_pixels_is_refused_before_they_are_read() {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 60_000, 60_000);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        // the header alone: no pixel follows
        drop(encoder.write_header().expect("a header"));
        assert!(matches!(read(&bytes), Err(PixelsError::Size)));
    }
}
