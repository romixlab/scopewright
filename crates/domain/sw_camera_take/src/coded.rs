//! What the frames of a camera are to a decoder: the parameters of their stream, and which of them starts a group.

use eventfull_camera_in::{ColourRange, Format, FourCc, Interval};
use eventfull_core::{FrameType, Ratio32, StreamKind, StreamMediaOwned, StreamParamsOwned, VideoParamsOwned};

/// The frames' timestamps count nanoseconds.
pub(crate) const NANOSECONDS: Ratio32 = Ratio32 { num: 1, den: 1_000_000_000 };

/// Not known, as FFmpeg numbers a profile and a level.
const UNKNOWN: i32 = -99;
/// Not known, as ITU-T H.273 numbers primaries, transfers and matrices.
const UNSPECIFIED: u32 = 2;
/// Every sample from 0 to 255, and Y from 16 to 235, as FFmpeg numbers a range; 0 is not known.
const FULL: u32 = 2;
/// See [FULL].
const LIMITED: u32 = 1;
/// Whole pictures, not fields.
const PROGRESSIVE: u32 = 1;

/// How long a start code is: 0, 0, 1.
const START_CODE: [u8; 3] = [0, 0, 1];
/// The bits of a NAL unit's first byte that hold its type.
const NAL_TYPE: u8 = 0x1f;
/// A slice of a picture that a decode starts at.
const NAL_IDR: u8 = 5;

/// How the frames of a stream are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// Each a JPEG picture.
    Jpeg,
    /// H.264 with start codes.
    H264,
}

impl Codec {
    /// The codec of `pixels`; `None` for raw pictures and for what is not known here.
    // TODO(CAM-4): encode YUYV and NV12 as JPEG while they are recorded
    pub fn of(pixels: FourCc) -> Option<Self> {
        if pixels.is_jpeg() {
            Some(Self::Jpeg)
        } else {
            (pixels == FourCc::H264).then_some(Self::H264)
        }
    }

    /// Its name, as FFmpeg has it.
    fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "mjpeg",
            Self::H264 => "h264",
        }
    }

    /// What `frame` is in its group.
    pub(crate) fn frame_type(self, frame: &[u8]) -> FrameType {
        match self {
            Self::Jpeg => FrameType::Idr,
            Self::H264 if starts_group(frame) => FrameType::Idr,
            Self::H264 => FrameType::Picture,
        }
    }

    /// The parameters of a stream of `format`.
    pub(crate) fn params(self, format: &Format) -> StreamParamsOwned {
        StreamParamsOwned {
            index: 0,
            kind: StreamKind::Video,
            codec: self.name().to_owned(),
            codec_tag: 0,
            time_base: NANOSECONDS,
            // H.264 of a camera carries its parameter sets with each group
            extradata: Vec::new(),
            bit_rate: 0,
            bits_per_coded_sample: 0,
            bits_per_raw_sample: 0,
            profile: UNKNOWN,
            level: UNKNOWN,
            side_data: Vec::new(),
            media: StreamMediaOwned::Video(VideoParamsOwned {
                width: format.width.get(),
                height: format.height.get(),
                format: None,
                sample_aspect: Ratio32 { num: 0, den: 1 },
                frame_rate: format.interval.and_then(rate),
                field_order: PROGRESSIVE,
                color_range: match (self, format.colour.range) {
                    (_, ColourRange::Full) | (Self::Jpeg, ColourRange::Unstated) => FULL,
                    (_, ColourRange::Limited) => LIMITED,
                    _ => 0,
                },
                color_primaries: UNSPECIFIED,
                color_trc: UNSPECIFIED,
                color_space: UNSPECIFIED,
                chroma_location: 0,
                video_delay: 0,
            }),
        }
    }
}

/// Frames a second of `interval`.
fn rate(interval: Interval) -> Option<Ratio32> {
    Some(Ratio32 {
        num: i32::try_from(interval.den()).ok()?,
        den: i32::try_from(interval.num()).ok()?,
    })
}

/// Whether the first slice in `frame`, H.264 with start codes, is of a picture that a decode starts at.
fn starts_group(frame: &[u8]) -> bool {
    let types = frame
        .windows(START_CODE.len() + 1)
        .filter(|at| at.starts_with(&START_CODE))
        .map(|at| at[START_CODE.len()] & NAL_TYPE);
    // before the slices come the parameter sets
    types.into_iter().find(|kind| (1..=NAL_IDR).contains(kind)) == Some(NAL_IDR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_starts_at_an_idr_slice_after_its_parameter_sets() {
        let sets = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3];
        let with = |slice: u8| [&sets[..], &[0, 0, 1, slice, 9, 9]].concat();
        assert!(starts_group(&with(0x65)));
        assert!(!starts_group(&with(0x41)), "predicted from the one before");
        assert!(!starts_group(&sets), "no picture");
        assert!(!starts_group(&[0, 0, 1]), "cut in the start code");
        assert!(!starts_group(&[]));
    }

    #[test]
    fn raw_pictures_have_no_codec() {
        assert_eq!(Codec::of(FourCc::MJPG), Some(Codec::Jpeg));
        assert_eq!(Codec::of(FourCc::H264), Some(Codec::H264));
        assert_eq!(Codec::of(FourCc::YUYV), None);
        assert_eq!(Codec::of(FourCc::NV12), None);
    }
}
