//! The video chosen as the commands take it, and what follows from it: its frames, its length and what one frame shows.

use crate::request::{FilmView, PictureOf};
use egui::Vec2;
use sw_api::sw_picture_api::LanePicture;
use sw_api::sw_picture_api::video::{CLIP_FRAMES_MAX, ClipSpan, RENDERED_PIXELS_MAX, Rendering, SceneOwned, SceneSound, Speed};
use sw_api_types::ww_si::units::Frame;
use sw_api_types::ww_si::{Count, Nanos, Percent};
use sw_api_types::{SessionTime, TimeRange, TrackId, cut_text};

/// A second.
const SECOND: Nanos<u64> = Nanos::new(1_000_000_000);
/// The seconds of a minute and the minutes of an hour.
const SIXTY: u64 = 60;
/// Digits of a number written together.
const GROUP: usize = 3;
/// The speeds offered: recorded time, and the time of the film it takes.
pub(super) const SPEEDS: [Speed; 11] = [
    Speed { times: 1, over: 1000 },
    Speed { times: 1, over: 100 },
    Speed { times: 1, over: 10 },
    Speed { times: 1, over: 4 },
    Speed { times: 1, over: 2 },
    Speed::RECORDED,
    Speed { times: 2, over: 1 },
    Speed { times: 4, over: 1 },
    Speed { times: 10, over: 1 },
    Speed { times: 100, over: 1 },
    Speed { times: 1000, over: 1 },
];

/// A frame of the video that the preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moment {
    First,
    Middle,
    Last,
}

/// A video as it is chosen.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    /// What it shows.
    pub(super) scene: SceneOwned,
    /// How it is drawn.
    pub(super) how: Rendering,
    /// What the playhead moves over.
    pub(super) span: TimeRange,
}

impl Plan {
    /// The video of `view` over `span`, `points` large, whose view shows `follows` at once, drawn as `how` says.
    pub(super) fn new(view: FilmView, (span, follows): (TimeRange, Option<Nanos<u64>>), points: Vec2, how: Rendering) -> Self {
        let (width, height) = (points.x.round() as u16, points.y.round() as u16);
        let scene = match view {
            FilmView::Lane(track) => SceneOwned::Lane {
                picture: LanePicture { track, span: Some(span), width, height, theme: None },
                follows,
            },
            FilmView::Xy(pair) => SceneOwned::Xy { pair, span, width, height },
            FilmView::Robot { set, beside, .. } => SceneOwned::Robot {
                // the project keeps no set with a longer name
                set: cut_text(&set),
                beside,
                span,
                follows,
                width,
                height,
            },
        };
        Self { scene, how, span }
    }

    /// How many frames it has: one for each step of the rate that begins before the span ends.
    pub(super) fn frames(&self) -> Count<Frame, u64> {
        let recorded = i128::from(self.span.end.raw()) - i128::from(self.span.start.raw());
        let recorded = u128::try_from(recorded).unwrap_or_default();
        let Speed { times, over } = self.how.speed;
        let steps = recorded * u128::from(over) * u128::from(self.how.rate.get());
        let step = u128::from(times.unsigned_abs()) * u128::from(SECOND.get());
        Count::new(u64::try_from(steps.div_ceil(step.max(1))).unwrap_or(u64::MAX))
    }

    /// Where in the video frame `at` stands.
    fn time_of(&self, at: u64) -> ClipSpan {
        let since = u128::from(at) * u128::from(SECOND.get()) / u128::from(self.how.rate.get().max(1));
        ClipSpan::new(u64::try_from(since).unwrap_or(u64::MAX))
    }

    /// How long it is.
    pub(super) fn length(&self) -> ClipSpan {
        self.time_of(self.frames().get())
    }

    /// Width and height of a frame: whole pairs of pixels, as the video's format takes them.
    pub(super) fn pixels(&self) -> [u32; 2] {
        let points = match self.scene {
            SceneOwned::Lane { picture, .. } => [picture.width, picture.height],
            SceneOwned::Xy { width, height, .. } | SceneOwned::Robot { width, height, .. } => [width, height],
            SceneOwned::Unknown(_) => [0, 0],
        };
        points.map(|side| (u32::from(side) * u32::from(self.how.scale.get()) / 100).max(SIDE_MIN) & !1)
    }

    /// Why no video is made so; `None`: it can be.
    pub(super) fn fault(&self) -> Option<String> {
        if let Some(fault) = self.scene.fault().or_else(|| self.how.fault()) {
            return Some(format!("No video can be made so: {fault}"));
        }
        let [width, height] = self.pixels();
        if width.saturating_mul(height) > RENDERED_PIXELS_MAX {
            let max = grouped(RENDERED_PIXELS_MAX.into());
            return Some(format!("A frame has more than {max} pixels: take a smaller size or a smaller scale"));
        }
        let max = u64::from(CLIP_FRAMES_MAX.get());
        (self.frames().get() > max).then(|| {
            let max = grouped(max);
            format!("A video has at most {max} frames: take a shorter span, a higher speed or fewer frames a second")
        })
    }

    /// Its length and its frames, in words.
    pub(super) fn words(&self) -> String {
        let [width, height] = self.pixels().map(|side| grouped(side.into()));
        let frames = grouped(self.frames().get());
        format!("{} long, {frames} frames of {width} × {height} pixels", length_words(self.length()))
    }

    /// Its frame at `moment`, as the view draws it.
    pub(super) fn frame(&self, moment: Moment) -> PictureOf {
        let last = self.frames().get().saturating_sub(1);
        let frame = match moment {
            Moment::First => 0,
            Moment::Middle => last / 2,
            Moment::Last => last,
        };
        let passed = self.how.speed.shown(self.time_of(frame)).map_or(i64::MAX, Nanos::get);
        let at = self.span.start.raw().saturating_add(passed).min(self.span.end.raw());
        let at = SessionTime::new(Nanos::new(at));
        let span = match self.scene {
            SceneOwned::Lane { follows, .. } | SceneOwned::Robot { follows, .. } => Some(seen(self.span, follows, at)),
            SceneOwned::Xy { .. } | SceneOwned::Unknown(_) => None,
        };
        let beside = if let SceneOwned::Robot { beside, .. } = self.scene {
            beside
        } else {
            None
        };
        PictureOf { view: 0, span, at: Some(at), beside }
    }
}

/// What a view that shows `follows` of `span` at once shows with the playhead `at`: the playhead stands in its middle, but
/// near both ends of the span.
fn seen(span: TimeRange, follows: Option<Nanos<u64>>, at: SessionTime) -> TimeRange {
    let (start, end) = (span.start.raw(), span.end.raw());
    let shown = follows.and_then(|shown| i64::try_from(shown.get()).ok());
    let Some(shown) = shown.filter(|shown| *shown < end.saturating_sub(start)) else {
        return span;
    };
    let from = at.raw().saturating_sub(shown / 2).clamp(start, end - shown);
    let time = |at: i64| SessionTime::new(Nanos::new(at));
    TimeRange { start: time(from), end: time(from + shown) }
}

/// The speed nearest to `times` as fast as recorded, in whole numbers without a common divisor.
pub(super) fn speed_of(times: f64) -> Speed {
    for over in [1000_u16, 100, 10, 1] {
        let shown = (times * f64::from(over)).round();
        if (1.0..=f64::from(i16::MAX)).contains(&shown) {
            let shown = shown as u16;
            let common = divisor(shown, over);
            return Speed { times: (shown / common) as i16, over: over / common };
        }
    }
    Speed::RECORDED
}

/// The greatest common divisor of `a` and `b`, at least 1.
fn divisor(mut a: u16, mut b: u16) -> u16 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// How many times faster than recorded `speed` is.
pub(super) fn times_of(speed: Speed) -> f64 {
    f64::from(speed.times) / f64::from(speed.over.max(1))
}

/// `speed` as the list names it: "1/10×".
pub(super) fn speed_words(speed: Speed) -> String {
    match speed {
        Speed { times, over: 1 } => format!("{times}×"),
        Speed { times: 1, over } => format!("1/{over}×"),
        _ => format!("{}×", times_of(speed)),
    }
}

/// How `length` reads: "4.500 s", "2:05 min", "1:02:05 h".
fn length_words(length: ClipSpan) -> String {
    let seconds = length.get() / SECOND.get();
    let (minutes, second) = (seconds / SIXTY, seconds % SIXTY);
    let (hours, minute) = (minutes / SIXTY, minutes % SIXTY);
    match (hours, minutes) {
        (0, 0) => format!("{:.3} s", length.get() as f64 / SECOND.get() as f64),
        (0, _) => format!("{minute}:{second:02} min"),
        _ => format!("{hours}:{minute:02}:{second:02} h"),
    }
}

/// `number` with a space between its thousands.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut words = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(GROUP) {
            words.push(' ');
        }
        words.push(digit);
    }
    words
}

/// The phase of the job, "frame 812 of 2400", with its numbers in groups.
pub(super) fn phase_words(phase: &str) -> String {
    let word = |word: &str| word.parse().map_or_else(|_| word.to_owned(), grouped);
    phase.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// The phase of its job while those before it are drawn.
pub(super) const QUEUED: &str = "waiting";

/// The shortest side of a video, in pixels: a smaller one is drawn as large.
const SIDE_MIN: u32 = 16;

/// How a video is drawn at first: `rate` frames a second, as fast as recorded, two pixels a point.
pub(super) const fn drawn_at(rate: Count<Frame, u8>) -> Rendering {
    Rendering {
        rate,
        speed: Speed::RECORDED,
        scale: Percent::new(200),
        sound: SceneSound::Silent,
    }
}

/// The sound of the lane `of`, or none.
pub(super) fn sound_of(of: Option<TrackId>) -> SceneSound {
    of.map_or(SceneSound::Silent, SceneSound::Of)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn range(start: i64, end: i64) -> TimeRange {
        let time = |at| SessionTime::new(Nanos::new(at));
        TimeRange { start: time(start), end: time(end) }
    }

    /// A lane's video over `span` at `rate` and `speed`, whose view shows `follows` at once.
    fn plan(span: TimeRange, follows: Option<u64>, (rate, speed): (u8, Speed)) -> Plan {
        let how = Rendering { speed, ..drawn_at(Count::new(rate)) };
        Plan::new(FilmView::Lane(TrackId(7)), (span, follows.map(Nanos::new)), vec2(480.0, 241.0), how)
    }

    #[test]
    fn the_frames_are_the_span_by_the_speed_times_the_rate() {
        let second = range(5_000_000_000, 6_000_000_000);
        let of = |rate, times, over| plan(second, None, (rate, Speed { times, over })).frames().get();
        assert_eq!(of(30, 1, 1), 30);
        assert_eq!(of(60, 1, 1000), 60_000);
        assert_eq!(of(30, 1000, 1), 1, "a video has a frame at least");
        assert_eq!(
            plan(range(0, 1_000_000_001), None, (30, Speed::RECORDED)).frames().get(),
            31,
            "31 begin before its end"
        );
    }

    #[test]
    fn a_frame_has_pairs_of_pixels() {
        let mut plan = plan(range(0, 1_000), None, (30, Speed::RECORDED));
        assert_eq!(plan.pixels(), [960, 482]);
        plan.how.scale = Percent::new(100);
        assert_eq!(plan.pixels(), [480, 240]);
    }

    #[test]
    fn a_video_past_a_limit_says_what_to_change() {
        let hours = 40 * 3_600 * 1_000_000_000;
        let long = plan(range(0, hours), None, (60, Speed::RECORDED)).fault();
        assert!(long.is_some_and(|why| why.contains("8 388 608 frames") && why.contains("shorter span")));
        assert_eq!(plan(range(0, hours), None, (60, Speed { times: 10, over: 1 })).fault(), None);
        let mut large = plan(range(0, 1_000), None, (30, Speed::RECORDED));
        large.scene = Plan::new(FilmView::Lane(TrackId(7)), (large.span, None), vec2(4096.0, 4096.0), large.how).scene;
        assert!(large.fault().is_some_and(|why| why.contains("smaller scale")));
        assert!(plan(range(5, 5), None, (30, Speed::RECORDED)).fault().is_some(), "no span");
    }

    #[test]
    fn the_view_follows_the_playhead_but_at_the_ends() {
        let plan = plan(range(0, 10_000_000_000), Some(2_000_000_000), (10, Speed::RECORDED));
        let shown = |moment| {
            let of = plan.frame(moment);
            (of.span, of.at.map(|at| at.raw()))
        };
        assert_eq!(shown(Moment::First), (Some(range(0, 2_000_000_000)), Some(0)));
        assert_eq!(shown(Moment::Middle), (Some(range(3_900_000_000, 5_900_000_000)), Some(4_900_000_000)));
        assert_eq!(shown(Moment::Last), (Some(range(8_000_000_000, 10_000_000_000)), Some(9_900_000_000)));
    }

    #[test]
    fn a_view_that_shows_more_than_the_span_stands_still() {
        let span = range(0, 1_000);
        assert_eq!(seen(span, Some(Nanos::new(1_000)), span.end), span);
        assert_eq!(seen(span, None, span.end), span);
    }

    #[test]
    fn a_typed_speed_is_the_nearest_fraction() {
        let speed = |times, over| Speed { times, over };
        for (typed, is) in [
            (1.0, speed(1, 1)),
            (0.001, speed(1, 1000)),
            (0.25, speed(1, 4)),
            (2.5, speed(5, 2)),
            (1000.0, speed(1000, 1)),
        ] {
            assert_eq!(speed_of(typed), is, "{typed}");
        }
        for offered in SPEEDS {
            assert_eq!(speed_of(times_of(offered)), offered, "typed and picked are the same");
        }
    }

    #[test]
    fn numbers_and_lengths_read_as_a_person_writes_them() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(812), "812");
        assert_eq!(grouped(8_388_608), "8 388 608");
        assert_eq!(phase_words("frame 812 of 2400"), "frame 812 of 2 400");
        let words = |ms: u64| length_words(ClipSpan::new(ms * 1_000_000));
        assert_eq!([words(4_500), words(125_000), words(3_725_000)], ["4.500 s", "2:05 min", "1:02:05 h"]);
        assert_eq!(speed_words(Speed { times: 1, over: 10 }), "1/10×");
        assert_eq!(speed_words(Speed { times: 5, over: 2 }), "2.5×");
    }
}
