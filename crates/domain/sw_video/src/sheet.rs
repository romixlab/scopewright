//! Many frames of a film on one picture, each with its times below it.

use crate::frames::clip_time;
use crate::read::ClipRead;
use sw_picture_api::video::{ClipSpan, SHEET_CELLS_MAX, SheetOwned, SheetTimesOwned, VideoError};

/// The frames of `clip` at `times` on one picture `width` pixels wide.
///
/// # Errors
///
/// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
// TODO(PLAT-82): decode the frames, write the times below them and pack the sheet within the limits of a picture
pub(crate) fn sheet(clip: &ClipRead, times: &SheetTimesOwned, _width: u16) -> Result<SheetOwned, VideoError> {
    places(clip, times)?;
    Err(VideoError::NotWritten)
}

/// The times of the clip that `times` names, in the order asked.
///
/// # Errors
///
/// [VideoError::NoSuchTime] for one past the clip, and for none.
pub(crate) fn places(clip: &ClipRead, times: &SheetTimesOwned) -> Result<Vec<ClipSpan>, VideoError> {
    let places = match times {
        SheetTimesOwned::Even(count) => {
            let count = u64::from(count.get()).min(SHEET_CELLS_MAX as u64);
            // the last one is a moment before the end, where the last frame stands
            let last = clip.info.length.get().saturating_sub(1);
            let place = |n: u64| ClipSpan::new((u128::from(last) * u128::from(n) / u128::from((count - 1).max(1))) as u64);
            (0..count).map(place).collect()
        }
        SheetTimesOwned::At(times) => times.iter().map(|at| clip_time(clip, *at)).collect::<Result<Vec<_>, _>>()?,
        SheetTimesOwned::Unknown(_) => Vec::new(),
    };
    if places.is_empty() || clip.info.length.get() == 0 {
        return Err(VideoError::NoSuchTime);
    }
    Ok(places)
}
