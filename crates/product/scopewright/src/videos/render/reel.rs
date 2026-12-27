//! When each frame of a film stands, what time it shows and how large it is. Every time is counted from the start of the
//! film in whole nanoseconds, never summed up.

use eventfull_export_video::SIDE_MIN;
use sw_api::sw_api_types::{SessionTime, TimeRange};
use sw_api::sw_picture_api::video::{CLIP_FRAMES_MAX, ClipSpan, Rendering, Speed};
use ww_si::units::Frame;
use ww_si::{Count, Nanos, Percent, Permille};

/// The nanoseconds of a second.
const SECOND: u128 = 1_000_000_000;
/// What a side is made smaller by, in pixels, where its points would round up to one pixel more.
const HAIR: f32 = 0.01;

/// The frames of a film over a span.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reel {
    start: SessionTime,
    speed: Speed,
    rate: Count<Frame, u8>,
    frames: Count<Frame, u32>,
}

impl Reel {
    /// The frames over `span`, drawn as `how` says: the last one is the last before the end of the span.
    ///
    /// # Errors
    ///
    /// In words, when time does not run forward or the film has more frames than a clip.
    pub(super) fn new(span: TimeRange, how: &Rendering) -> Result<Self, &'static str> {
        let passed = u128::from(span.end.raw().abs_diff(span.start.raw()));
        let times = u128::try_from(how.speed.times).ok().filter(|times| *times > 0);
        let times = times.ok_or("A film of recorded time runs forward")?;
        // the first nanosecond of the film that shows the end of the span
        let end = (passed * u128::from(how.speed.over)).div_ceil(times);
        let frames = (end * u128::from(how.rate.get())).div_ceil(SECOND);
        let frames = u32::try_from(frames).ok().filter(|frames| *frames <= CLIP_FRAMES_MAX.get());
        let frames = frames.ok_or("The film has more frames than a clip holds")?;
        if frames == 0 {
            return Err("The film has no frame");
        }
        Ok(Self {
            start: span.start,
            speed: how.speed,
            rate: how.rate,
            frames: Count::new(frames),
        })
    }

    /// Where the playhead stands on the first frame.
    pub(super) fn start(&self) -> SessionTime {
        self.start
    }

    /// How many there are.
    pub(super) fn frames(&self) -> Count<Frame, u32> {
        self.frames
    }

    /// When the frame after `before` others stands; after all of them, the end of the film.
    pub(super) fn at(&self, before: Count<Frame, u32>) -> ClipSpan {
        let rate = u64::from(self.rate.get().max(1));
        // a u64 holds 2^32 seconds in nanoseconds
        Nanos::new(u64::from(before.get()) * SECOND as u64 / rate)
    }

    /// Where the playhead stands on that frame; `None` past what a session time holds.
    pub(super) fn playhead(&self, before: Count<Frame, u32>) -> Option<SessionTime> {
        let passed = self.speed.shown(self.at(before))?;
        self.start.raw().checked_add(passed.get()).map(|at| SessionTime::new(Nanos::new(at)))
    }

    /// How much of the film `written` frames are.
    pub(super) fn done(&self, written: Count<Frame, u32>) -> Permille<u16> {
        let done = u64::from(written.get()) * 1000 / u64::from(self.frames.get().max(1));
        Permille::new(u16::try_from(done.min(1000)).unwrap_or(1000))
    }
}

/// The size of a film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Canvas {
    /// What the view gets, in points.
    pub(super) points: [f32; 2],
    /// The pixels of a point.
    pub(super) scale: f32,
    /// Its even pixels.
    pub(super) pixels: [u16; 2],
}

impl Canvas {
    /// The scene's `points` at `scale`, down to even pixels.
    pub(super) fn new(points: [u16; 2], scale: Percent<u8>) -> Self {
        let percent = u32::from(scale.get().max(1));
        let pixels = points.map(|side| {
            let whole = (u32::from(side) * percent / 100).max(SIDE_MIN);
            u16::try_from(whole & !1).unwrap_or(u16::MAX - 1)
        });
        let scale = percent as f32 / 100.0;
        let points = pixels.map(|side| {
            let side = f32::from(side);
            let exact = side / scale;
            // a picture rounds its pixels up, and an odd one is no film's
            if (exact * scale).ceil() > side {
                (side - HAIR) / scale
            } else {
                exact
            }
        });
        Self { points, scale, pixels }
    }
}

#[cfg(test)]
mod tests {
    use super::{Canvas, Reel};
    use sw_api::sw_api_types::{SessionTime, TimeRange};
    use sw_api::sw_picture_api::video::{Rendering, SceneSound, Speed};
    use ww_si::{Count, Nanos, Percent};

    fn reel(span: [i64; 2], rate: u8, (times, over): (i16, u16)) -> Result<Reel, &'static str> {
        let [start, end] = span.map(|ns| SessionTime::new(Nanos::new(ns)));
        let how = Rendering {
            rate: Count::new(rate),
            speed: Speed { times, over },
            scale: Percent::new(100),
            sound: SceneSound::Silent,
        };
        Reel::new(TimeRange { start, end }, &how)
    }

    #[test]
    fn frames_stand_at_whole_nanoseconds_from_the_start() {
        // a second of the recording in three of the film
        let reel = reel([500, 1_000_000_500], 30, (1, 3)).expect("a film");
        assert_eq!(reel.frames().get(), 90);
        let of = |frame| (reel.at(Count::new(frame)).get(), reel.playhead(Count::new(frame)).expect("in time").raw());
        assert_eq!(of(0), (0, 500));
        assert_eq!(of(1), (33_333_333, 11_111_611));
        assert_eq!(of(30), (1_000_000_000, 333_333_833), "no rounding adds up");
        assert_eq!(of(89), (2_966_666_666, 988_889_388), "the last before the end");
        assert_eq!(reel.at(reel.frames()).get(), 3_000_000_000, "the film ends a frame later");
    }

    #[test]
    fn the_last_frame_is_the_last_one_before_the_end_of_the_span() {
        for (length, rate, speed) in [
            (1, 30, (1, 1)),
            (33_333_333, 30, (1, 1)),
            (33_333_334, 30, (1, 1)),
            (1_000_000_007, 60, (1000, 1)),
            (999, 7, (1, 1000)),
            (7_777_777_777, 25, (7, 3)),
        ] {
            let reel = reel([0, length], rate, speed).expect("a film");
            let last = Count::new(reel.frames().get() - 1);
            assert!(reel.playhead(last).expect("in time").raw() < length, "{length} at {rate}, {speed:?}");
            assert!(reel.playhead(reel.frames()).expect("in time").raw() >= length, "{length} at {rate}, {speed:?}");
        }
    }

    #[test]
    fn a_film_runs_forward_and_has_as_many_frames_as_a_clip_at_most() {
        assert!(reel([0, 1_000], 30, (0, 1)).is_err());
        assert!(reel([0, 1_000], 30, (-1, 1)).is_err());
        assert!(reel([0, i64::MAX], 60, (1, 1000)).is_err());
    }

    #[test]
    fn a_film_is_as_large_as_its_scene_down_to_even_pixels() {
        assert_eq!(
            Canvas::new([800, 240], Percent::new(100)),
            Canvas { points: [800.0, 240.0], scale: 1.0, pixels: [800, 240] }
        );
        assert_eq!(Canvas::new([801, 333], Percent::new(150)).pixels, [1200, 498]);
        assert_eq!(Canvas::new([100, 100], Percent::new(1)).pixels, [16, 16], "no film is smaller");
        for percent in 1..=200 {
            for side in [100, 333, 801, 1919, 4096] {
                let canvas = Canvas::new([side, 100], Percent::new(percent));
                let drawn = (canvas.points[0] * canvas.scale).ceil();
                assert!((drawn - f32::from(canvas.pixels[0])).abs() < 0.5, "{side} at {percent} %: {drawn}");
            }
        }
    }
}
