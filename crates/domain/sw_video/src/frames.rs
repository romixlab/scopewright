//! One frame of a film as a picture, and where in a clip a session time is.

use crate::read::ClipRead;
use sw_api_types::SessionTime;
use sw_picture_api::video::{ClipFrameOwned, ClipSpan, ClipTime, ShownStretch, VideoError};
use ww_si::Percent;

/// The frame of `clip` at a time, at `scale` of its size.
///
/// # Errors
///
/// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
// TODO(PLAT-82): decode the frame with `eventfull_export_video::Movie` and pack it within the limits of a picture
pub(crate) fn frame(clip: &ClipRead, at: ClipTime, _scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError> {
    clip_time(clip, at)?;
    Err(VideoError::NotWritten)
}

/// Where in `clip` the time `at` is.
///
/// # Errors
///
/// [VideoError::NoSuchTime] past the clip, and for a session time the playhead was not at.
pub(crate) fn clip_time(clip: &ClipRead, at: ClipTime) -> Result<ClipSpan, VideoError> {
    let length = clip.info.length;
    let found = match at {
        ClipTime::Clip(at) => Some(at),
        ClipTime::Session(at) => {
            let ends = clip.info.shows.iter().skip(1).map(|next| next.from).chain([length]);
            clip.info.shows.iter().zip(ends).find_map(|(stretch, end)| within(*stretch, end, at))
        }
        ClipTime::Unknown(_) => None,
    };
    found.filter(|at| *at < length).ok_or(VideoError::NoSuchTime)
}

/// Where the playhead was `at` a session time in the stretch that ends at `end` of the clip.
fn within(stretch: ShownStretch, end: ClipSpan, at: SessionTime) -> Option<ClipSpan> {
    let playhead = stretch.playhead?;
    let passed = i128::from(at.raw()) - i128::from(playhead.raw());
    let times = i128::from(stretch.speed.times);
    let film = match passed {
        0 => 0,
        _ if times == 0 => return None,
        // the first frame that shows it: rounded up
        _ => -(-passed * i128::from(stretch.speed.over)).div_euclid(times),
    };
    let from = i128::from(stretch.from.get()) + film;
    let is_in = film >= 0 && from < i128::from(end.get());
    is_in.then(|| u64::try_from(from).ok()).flatten().map(ClipSpan::new)
}

/// Where the playhead stood in `clip` at `at`.
#[cfg(feature = "test-support")]
pub(crate) fn playhead(clip: &ClipRead, at: ClipSpan) -> Option<SessionTime> {
    let stretch = clip.info.shows.iter().rfind(|stretch| stretch.from <= at)?;
    let passed = stretch.speed.shown(ClipSpan::new(at.get() - stretch.from.get()))?;
    let raw = stretch.playhead?.raw().checked_add(passed.get())?;
    Some(SessionTime::new(ww_si::Nanos::new(raw)))
}
