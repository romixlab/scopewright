//! What a camera is asked for: the size, the rate and the controls nearest to what the person chose.

use eventfull_camera_in::{
    Ask, ControlKind, ControlOwned, ControlRangeOwned, ControlSettingOwned, Format, FourCc, Interval, OfferOwned, SIDE_MAX,
};
use sw_camera_api::{CAMERA_OFFERS_MAX, CAMERA_RATES_MAX, CameraCodec, CameraFormat, CameraOfferOwned, CameraSetUp, CameraSize};
use sw_camera_take::Codec;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The size a camera records at first.
const SIZE: CameraSize = CameraSize { width: 1_920, height: 1_080 };
/// The rate it records at first, in thousandths of a frame a second.
const RATE: u32 = 30_000;
/// The entry of a list of ways to expose that leaves the time to the caller, where no name tells: V4L2's number of it.
const MANUAL: u32 = 1;

/// Why a camera that sends raw pictures alone is not opened.
const RAW: &str = "This camera sends raw pictures only. They are not recorded yet.";

/// The coding of `pixels` as an answer tells it; `None` where such frames are not recorded.
pub(crate) fn codec(pixels: FourCc) -> Option<CameraCodec> {
    Codec::of(pixels).map(|codec| match codec {
        Codec::Jpeg => CameraCodec::Jpeg,
        Codec::H264 => CameraCodec::H264,
    })
}

/// Frames a second of `interval`, in thousandths.
pub(crate) fn rate(interval: Interval) -> u32 {
    let rate = u64::from(interval.den()) * 1_000 / u64::from(interval.num());
    u32::try_from(rate).unwrap_or(u32::MAX)
}

/// `format` as an answer tells it.
pub(crate) fn told(format: &Format) -> Option<CameraFormat> {
    Some(CameraFormat {
        width: format.width.get(),
        height: format.height.get(),
        codec: codec(format.pixels)?,
        rate: format.interval.map_or(0, rate),
    })
}

/// How far `size` is from `wanted`, in pixels.
fn off_by(size: CameraSize, wanted: CameraSize) -> u64 {
    let pixels = |size: CameraSize| u64::from(size.width) * u64::from(size.height);
    pixels(size).abs_diff(pixels(wanted))
}

/// The size of `offer` nearest to `wanted`: that one, or the largest it has.
fn size(offer: &OfferOwned, wanted: CameraSize) -> CameraSize {
    let is_taken = offer.width.takes(ww_si::Count::new(wanted.width)) && offer.height.takes(ww_si::Count::new(wanted.height));
    if is_taken {
        wanted
    } else {
        CameraSize { width: offer.width.max.get(), height: offer.height.max.get() }
    }
}

/// The interval of `offer` nearest to `wanted`, in thousandths of a frame a second; `None` leaves it to the camera.
fn interval(offer: &OfferOwned, wanted: u32) -> Option<Interval> {
    let asked = Interval::new(1_000, wanted)?;
    if offer.intervals.is_empty() || offer.intervals.iter().any(|range| range.takes(asked)) {
        // the driver's own fraction where it names that very rate
        let own = offer.intervals.iter().flat_map(|range| [range.min, range.max]).find(|own| own.same(asked));
        return Some(own.unwrap_or(asked));
    }
    let ends = offer.intervals.iter().flat_map(|range| [range.min, range.max]);
    ends.min_by_key(|end| rate(*end).abs_diff(wanted))
}

/// What to ask of a camera with `offers` as `set_up` says: the nearest size, JPEG before H.264, the nearest rate.
///
/// # Errors
///
/// It sends nothing that is recorded.
pub(crate) fn ask(offers: &[OfferOwned], set_up: &CameraSetUp) -> Result<Ask, String> {
    let wanted = set_up.size.unwrap_or(SIZE);
    let usable = offers.iter().filter(|offer| codec(offer.pixels).is_some());
    let sized = usable.map(|offer| (offer, size(offer, wanted)));
    let sized = sized.filter(|(_, size)| size.width.max(size.height) <= SIDE_MAX.get());
    let rate_wanted = set_up.rate.unwrap_or(RATE);
    let rate_off = |offer: &OfferOwned| interval(offer, rate_wanted).map_or(0, |interval| rate(interval).abs_diff(rate_wanted));
    let nearest = sized.min_by_key(|(offer, size)| (off_by(*size, wanted), !offer.pixels.is_jpeg(), rate_off(offer)));
    let (offer, size) = nearest.ok_or(RAW)?;
    Ok(Ask {
        pixels: offer.pixels,
        width: ww_si::Count::new(size.width),
        height: ww_si::Count::new(size.height),
        interval: interval(offer, rate_wanted),
    })
}

/// `offers` as an answer tells them: those that are recorded, the largest first.
pub(crate) fn offers(offers: &[OfferOwned]) -> MaxLen<Vec<CameraOfferOwned>, CAMERA_OFFERS_MAX> {
    let mut told: Vec<CameraOfferOwned> = offers.iter().filter_map(offer).collect();
    told.sort_by_key(|offer| core::cmp::Reverse(u64::from(offer.width) * u64::from(offer.height)));
    told.truncate(CAMERA_OFFERS_MAX);
    MaxLen::new(told).expect("cut to CAMERA_OFFERS_MAX")
}

fn offer(offer: &OfferOwned) -> Option<CameraOfferOwned> {
    let mut rates: Vec<u32> = offer.intervals.iter().flat_map(|range| [rate(range.min), rate(range.max)]).collect();
    rates.sort_unstable_by_key(|rate| core::cmp::Reverse(*rate));
    rates.dedup();
    rates.truncate(CAMERA_RATES_MAX);
    Some(CameraOfferOwned {
        width: offer.width.max.get(),
        height: offer.height.max.get(),
        codec: codec(offer.pixels)?,
        rates: MaxLen::new(rates).expect("cut to CAMERA_RATES_MAX"),
    })
}

fn of_kind(controls: &[ControlOwned], kind: ControlKind) -> Option<&ControlOwned> {
    controls.iter().find(|control| control.value.kind == kind)
}

/// Whether a camera with `controls` takes a fixed exposure.
pub(crate) fn takes_exposure(controls: &[ControlOwned]) -> bool {
    of_kind(controls, ControlKind::Exposure).is_some_and(|control| matches!(control.range, ControlRangeOwned::Time { .. }))
}

/// Whether a camera with `controls` can be told to keep its rate in dim light.
pub(crate) fn takes_rate_kept(controls: &[ControlOwned]) -> bool {
    of_kind(controls, ControlKind::MaySlowDown).is_some()
}

/// The controls to set before a camera with `controls` opens as `set_up` says, each by its number and in this order. What the
/// person did not choose goes back to the camera's own default.
///
/// # Errors
///
/// The camera has no control for what was chosen, or none for that time.
pub(crate) fn settings(controls: &[ControlOwned], set_up: &CameraSetUp) -> Result<Vec<(u32, ControlSettingOwned)>, String> {
    let mut settings = Vec::new();
    let mut by_default = |kind: ControlKind| {
        let control = of_kind(controls, kind)?;
        let default = control.default.clone().filter(|default| *default != control.value.setting)?;
        settings.push((control.value.id, default));
        Some(())
    };
    if set_up.exposure.is_none() {
        by_default(ControlKind::AutoExposure);
    }
    if !set_up.keeps_rate {
        by_default(ControlKind::MaySlowDown);
    }
    if set_up.keeps_rate {
        let slows = of_kind(controls, ControlKind::MaySlowDown).ok_or("This camera cannot be told to keep its frame rate.")?;
        settings.push((slows.value.id, ControlSettingOwned::Switch { on: false }));
    }
    if let Some(time) = set_up.exposure {
        if let Some(auto) = of_kind(controls, ControlKind::AutoExposure) {
            settings.push((auto.value.id, by_hand(auto)));
        }
        settings.push(exposure(controls, time)?);
    }
    Ok(settings)
}

/// The exposure `time`, on a step that the camera takes.
fn exposure(controls: &[ControlOwned], time: Nanos<u64>) -> Result<(u32, ControlSettingOwned), String> {
    let none = "This camera takes no fixed exposure.";
    let control = of_kind(controls, ControlKind::Exposure).ok_or(none)?;
    let ControlRangeOwned::Time { min, max, step } = &control.range else {
        return Err(none.to_owned());
    };
    if !(min.get()..=max.get()).contains(&time.get()) {
        let ms = |time: &Nanos<u64>| time.get() as f64 / 1e6;
        return Err(format!("This camera takes an exposure of {} to {} ms.", ms(min), ms(max)));
    }
    let past = time.get() - min.get();
    let on_step = past - past.checked_rem(step.get()).unwrap_or(0);
    Ok((control.value.id, ControlSettingOwned::Time { time: Nanos::new(min.get() + on_step) }))
}

/// The setting of `auto`, the control of who picks the exposure, that leaves it to the app.
fn by_hand(auto: &ControlOwned) -> ControlSettingOwned {
    let ControlRangeOwned::Choice { items } = &auto.range else {
        return ControlSettingOwned::Switch { on: false };
    };
    // the contract does not say which entry it is
    let named = items.iter().find(|item| item.name.to_lowercase().contains("manual"));
    let entry = named.or_else(|| items.iter().find(|item| item.index == MANUAL));
    ControlSettingOwned::Choice {
        index: entry.map_or(MANUAL, |entry| entry.index),
        name: entry.map(|entry| entry.name.clone()).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_camera_in::{CameraInput as _, FakeCamera, FakeInput, ProbeOwned};

    fn webcam() -> ProbeOwned {
        FakeInput::new([FakeCamera::webcam()]).probe(FakeCamera::WEBCAM_ID).expect("a webcam")
    }

    fn asked(set_up: CameraSetUp) -> (FourCc, u32, u32, u32) {
        let ask = ask(&webcam().offers, &set_up).expect("it sends JPEG");
        (ask.pixels, ask.width.get(), ask.height.get(), ask.interval.map_or(0, rate))
    }

    #[test]
    fn a_camera_records_full_hd_at_30_a_second_at_first() {
        assert_eq!(asked(CameraSetUp::default()), (FourCc::MJPG, 1_920, 1_080, 30_000));
    }

    #[test]
    fn the_size_and_the_rate_nearest_to_what_was_chosen_are_taken() {
        let size = |width, height| Some(CameraSize { width, height });
        let small = CameraSetUp {
            size: size(1_280, 720),
            rate: Some(60_000),
            ..CameraSetUp::default()
        };
        assert_eq!(asked(small), (FourCc::MJPG, 1_280, 720, 60_000));
        let none = CameraSetUp {
            size: size(640, 480),
            rate: Some(20_000),
            ..CameraSetUp::default()
        };
        assert_eq!(asked(none), (FourCc::MJPG, 1_280, 720, 30_000), "raw 640 x 480 is not recorded");
    }

    #[test]
    fn a_camera_with_raw_pictures_alone_says_so() {
        let raw: Vec<OfferOwned> = webcam().offers.into_iter().filter(|offer| !offer.compressed).collect();
        assert_eq!(raw.len(), 1);
        assert_eq!(ask(&raw, &CameraSetUp::default()), Err(RAW.to_owned()));
        assert!(offers(&raw).is_empty());
    }

    #[test]
    fn a_fixed_exposure_takes_the_automatic_off_first() {
        let controls = webcam().controls;
        let kind = |id: u32| controls.iter().find(|control| control.value.id == id).map(|control| control.value.kind);
        let set_up = CameraSetUp {
            exposure: Some(Nanos::new(10_000_000)),
            keeps_rate: true,
            ..CameraSetUp::default()
        };
        let settings = settings(&controls, &set_up).expect("a webcam takes both");
        let kinds: Vec<_> = settings.iter().filter_map(|(id, _)| kind(*id)).collect();
        assert_eq!(kinds, [ControlKind::MaySlowDown, ControlKind::AutoExposure, ControlKind::Exposure]);
    }

    #[test]
    fn an_exposure_out_of_reach_is_refused_with_what_the_camera_takes() {
        let set_up = CameraSetUp { exposure: Some(Nanos::new(u64::MAX)), ..CameraSetUp::default() };
        let refused = settings(&webcam().controls, &set_up).expect_err("no camera exposes for years");
        assert!(refused.contains("ms"), "{refused}");
    }
}
