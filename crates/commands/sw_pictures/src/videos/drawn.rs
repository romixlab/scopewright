//! How large a film of recorded time gets: its frames, and the pixels of each.

use sw_api_types::TimeRange;
use sw_picture_api::video::{CLIP_FRAMES_MAX, RENDERED_PIXELS_MAX, Rendering, SceneOwned};
use ww_si::units::Frame;
use ww_si::{Count, Percent};

/// The frames of a film over `span`; `None` for more than a clip holds.
pub(super) fn frames(span: TimeRange, how: &Rendering) -> Option<Count<Frame, u32>> {
    let passed = u128::try_from(i128::from(span.end.raw()) - i128::from(span.start.raw())).ok()?;
    // forward alone, as the check of `how` has it
    let times = u128::try_from(how.speed.times).ok().filter(|times| *times > 0)?;
    let film = passed * u128::from(how.speed.over) * u128::from(how.rate.get());
    let frames = u32::try_from(film.div_ceil(times * 1_000_000_000)).ok()?;
    Some(Count::new(frames)).filter(|frames| *frames <= CLIP_FRAMES_MAX)
}

/// Whether a frame of `scene` at `scale` has more pixels than one drawn may have.
pub(super) fn is_too_big(scene: &SceneOwned, scale: Percent<u8>) -> bool {
    let (width, height) = match scene {
        SceneOwned::Lane { picture, .. } => (picture.width, picture.height),
        SceneOwned::Xy { width, height, .. } | SceneOwned::Robot { width, height, .. } => (*width, *height),
        SceneOwned::Unknown(_) => return false,
    };
    let scaled = |side: u16| (u64::from(side) * u64::from(scale.get())).div_ceil(100);
    scaled(width) * scaled(height) > u64::from(RENDERED_PIXELS_MAX)
}

#[cfg(test)]
mod tests {
    use super::{frames, is_too_big};
    use sw_api_types::{SessionTime, TimeRange, TrackId};
    use sw_picture_api::LanePicture;
    use sw_picture_api::video::{Rendering, SceneOwned, SceneSound, Speed};
    use ww_si::{Count, Nanos, Percent};

    fn of(rate: u8, (times, over): (i16, u16)) -> Rendering {
        Rendering {
            rate: Count::new(rate),
            speed: Speed { times, over },
            scale: Percent::new(100),
            sound: SceneSound::Silent,
        }
    }

    #[test]
    fn the_frames_of_a_film_are_counted_in_whole_numbers() {
        let count = |nanos: i64, how: &Rendering| {
            let at = |raw| SessionTime::new(Nanos::new(raw));
            frames(TimeRange::new(at(-5), at(nanos - 5)).expect("a span"), how).map(Count::get)
        };
        let second = 1_000_000_000;
        assert_eq!(count(second, &of(60, (1, 1))), Some(60));
        assert_eq!(count(second, &of(60, (2, 1))), Some(30));
        assert_eq!(count(second, &of(60, (1, 3))), Some(180));
        assert_eq!(count(1, &of(1, (1000, 1))), Some(1), "a part of a frame is one");
        assert_eq!(count(8_388_608 * second, &of(1, (1, 1))), Some(8_388_608));
        assert_eq!(count(8_388_608 * second + 1, &of(1, (1, 1))), None);
        assert_eq!(count(i64::MAX - 5, &of(60, (1, 1000))), None);
    }

    #[test]
    fn a_frame_has_a_limit_of_pixels() {
        let picture = LanePicture {
            track: TrackId(1),
            span: None,
            width: 1920,
            height: 1080,
            theme: None,
        };
        let scene = SceneOwned::Lane { picture, follows: None };
        assert!(!is_too_big(&scene, Percent::new(200)), "3840 x 2160");
        let wider = SceneOwned::Lane { picture: LanePicture { width: 1921, ..picture }, follows: None };
        assert!(is_too_big(&wider, Percent::new(200)));
    }
}
