//! One frame of a film as a picture, and where in a clip a session time is.

use crate::read::{ClipRead, Pixels, Unread, not_read, open, percent, picture};
use std::time::Duration;
use sw_api_types::SessionTime;
use sw_picture_api::PICTURE_PIXELS_MAX;
use sw_picture_api::video::{ClipFrameOwned, ClipSpan, ClipTime, ShownStretch, VideoError};
use ww_si::prefix::One;
use ww_si::units::Hertz;
use ww_si::{Fixed, Nanos, Percent};

/// The rate of the clock of a film's frames: its file holds no time finer than one tick of it.
const CLOCK: Fixed<Hertz, One, u32> = Fixed::new(90_000);
/// The nanoseconds of a second.
const SECOND: u128 = 1_000_000_000;

/// The frame of `clip` that shows at a time, at `scale` of its size and less where a picture has no room for it.
///
/// # Errors
///
/// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
pub(crate) fn frame(clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError> {
    let asked = Asked::new(clip, at)?;
    read(clip, asked, scale).map_err(|why| not_read(&why))
}

fn read(clip: &ClipRead, asked: Asked, scale: Percent<u8>) -> Result<ClipFrameOwned, Unread> {
    let shot = open(clip)?.frame(asked.read()).map_err(Unread::Film)?;
    let at = begins(clip, asked, shot.since);
    let whole = Pixels::opaque(shot.size, &shot.rgba);
    let mut pixels = whole.scaled(fitted(whole.size, scale));
    loop {
        if let Some(png) = pixels.png()? {
            return Ok(ClipFrameOwned {
                at,
                playhead: playhead(clip, at),
                picture: picture(clip, pixels.size, percent(pixels.size[0], whole.size[0]), png),
            });
        }
        let half = pixels.size.map(|side| side / 2);
        if half.contains(&0) {
            return Err(Unread::NoRoom);
        }
        pixels = pixels.scaled(half);
    }
}

/// The size of a frame of `size` at `scale`, less where it would have more pixels than a picture.
fn fitted(size: [usize; 2], scale: Percent<u8>) -> [usize; 2] {
    let share = usize::from(scale.get()).min(100);
    let [width, height] = size.map(|side| (side * share / 100).max(1));
    if width * height <= PICTURE_PIXELS_MAX {
        return [width, height];
    }
    // wide enough for the product on a PC of 32 bits
    let square = PICTURE_PIXELS_MAX as u64 * width as u64 / height as u64;
    let less = (square.isqrt() as usize).clamp(1, width);
    [less, (less * height / width).max(1)]
}

/// A time a frame is asked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Where it is in the clip.
    pub(crate) at: ClipSpan,
    /// The last moment that is the same time to the one who asks.
    until: ClipSpan,
}

impl Asked {
    /// The place of `at` in `clip`.
    ///
    /// # Errors
    ///
    /// As [clip_time].
    pub(crate) fn new(clip: &ClipRead, at: ClipTime) -> Result<Self, VideoError> {
        let found = clip_time(clip, at)?;
        let until = match at {
            ClipTime::Session(_) => last_alike(clip, found),
            _ => found,
        };
        Ok(Self { at: found, until })
    }

    /// A place of the clip itself.
    pub(crate) fn place(at: ClipSpan) -> Self {
        Self { at, until: at }
    }

    /// The time to read the film at.
    pub(crate) fn read(self) -> Duration {
        Duration::from_nanos(self.until.get())
    }
}

/// The last moment at which the playhead stands on the same nanosecond as `at`. In a slow film a frame lies some
/// nanoseconds behind the first moment that shows its session time, as both are rounded.
fn last_alike(clip: &ClipRead, at: ClipSpan) -> ClipSpan {
    let shows = &clip.info.shows;
    let Some(stretch) = shows.iter().rfind(|stretch| stretch.from <= at) else {
        return at;
    };
    let (times, over) = (i128::from(stretch.speed.times), i128::from(stretch.speed.over.max(1)));
    if times <= 0 {
        return at;
    }
    let passed = i128::from(at.get() - stretch.from.get()) * times / over;
    // the first moment of the next nanosecond, less one
    let film = ((passed + 1) * over + times - 1) / times - 1;
    let next = shows.iter().map(|next| next.from).find(|from| *from > at).unwrap_or(clip.info.length);
    let end = i128::from(next.get()) - 1;
    let last = (i128::from(stretch.from.get()) + film).min(end);
    u64::try_from(last).map_or(at, |last| at.max(ClipSpan::new(last)))
}

/// When the frame begins that the film shows from `since` on. The file rounds a frame down to a tick, so what is known
/// better within that tick goes first: a change of the playhead's way, then the time asked.
pub(crate) fn begins(clip: &ClipRead, asked: Asked, since: Duration) -> ClipSpan {
    let since: ClipSpan = Nanos::new(u64::try_from(since.as_nanos()).unwrap_or(u64::MAX));
    let is_it = |at: &ClipSpan| *at >= since && tick(*at) == tick(since);
    let change = clip.info.shows.iter().map(|stretch| stretch.from).rfind(is_it);
    change.or(Some(asked.at).filter(is_it)).unwrap_or(since)
}

/// The tick of a film's clock that `at` falls into.
fn tick(at: ClipSpan) -> u128 {
    u128::from(at.get()) * u128::from(CLOCK.get()) / SECOND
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
pub(crate) fn playhead(clip: &ClipRead, at: ClipSpan) -> Option<SessionTime> {
    let stretch = clip.info.shows.iter().rfind(|stretch| stretch.from <= at)?;
    let passed = stretch.speed.shown(ClipSpan::new(at.get() - stretch.from.get()))?;
    let raw = stretch.playhead?.raw().checked_add(passed.get())?;
    Some(SessionTime::new(ww_si::Nanos::new(raw)))
}

#[cfg(test)]
mod tests {
    use super::{PICTURE_PIXELS_MAX, fitted};
    use ww_si::Percent;

    #[test]
    fn a_frame_is_as_large_as_asked_and_as_a_picture_may_be() {
        assert_eq!(fitted([1920, 1080], Percent::new(100)), [1920, 1080]);
        assert_eq!(fitted([1920, 1080], Percent::new(50)), [960, 540]);
        assert_eq!(fitted([1920, 1080], Percent::new(200)), [1920, 1080], "never larger than it is");
        assert_eq!(fitted([64, 32], Percent::new(0)), [1, 1]);
        for size in [[3840, 2160], [2160, 3840], [4096, 2024]] {
            let [width, height] = fitted(size, Percent::new(100));
            assert!(width * height <= PICTURE_PIXELS_MAX, "{width} × {height}");
            assert!(width * height > PICTURE_PIXELS_MAX * 99 / 100, "the room is used: {width} × {height}");
            assert!((width * size[1]).abs_diff(height * size[0]) <= size[0].max(size[1]), "its shape stays");
        }
    }
}
