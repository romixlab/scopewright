//! Samples without a header, read by settings.

use core::num::{NonZeroU16, NonZeroU32};
use std::io::Cursor;

use eventfull_reader_module::api::Amount;
use eventfull_reader_module::value;
use eventfull_sound::SoundShape;
use sw_sound_files::{ByteOrder, Number, RawLayout, SoundFile};
use sw_sound_reader::{RAW, RawNumber, RawOrder, RawSettings};
use ww_si::{Count, Hz};

use crate::direct::read;
use crate::host::{Got, Job};

/// The raw file `bytes` read by `settings`.
fn raw(bytes: &[u8], settings: &RawSettings) -> Result<Got, String> {
    let settings = vec![value(settings).expect("settings are written")];
    let job = Job { reader: RAW, settings, ..Job::new("a.raw", bytes) };
    job.read().map(|(got, _)| got)
}

#[test]
fn raw_samples_are_read_as_the_settings_say() {
    let bytes: Vec<u8> = (0..60_000u32).map(|n| ((n * 7919) >> 5) as u8).collect();
    let cases = [
        (RawNumber::I16, Number::I16, RawOrder::Little, ByteOrder::Little, 1),
        (RawNumber::I24, Number::I24, RawOrder::Big, ByteOrder::Big, 2),
        (RawNumber::U8, Number::U8, RawOrder::Little, ByteOrder::Little, 3),
        (RawNumber::MuLaw, Number::MuLaw, RawOrder::Little, ByteOrder::Little, 1),
    ];
    for (own, number, own_order, order, channels) in cases {
        let settings = RawSettings {
            rate: Hz::new(11_025),
            channels: Count::new(channels),
            number: own,
            order: own_order,
        };
        let got = raw(&bytes, &settings).unwrap_or_else(|e| panic!("{own:?}: {e}"));
        let shape = SoundShape {
            rate: NonZeroU32::new(11_025).expect("not zero"),
            channels: NonZeroU16::new(channels).expect("not zero"),
        };
        let layout = RawLayout { shape, number, order };
        let mut file = SoundFile::open_raw(Box::new(Cursor::new(bytes.clone())), layout).expect("opens");
        let samples = file.head().samples.expect("its length says it").get();
        let direct = read(&mut file);
        assert!(got.values == direct.values, "{own:?}: other samples");
        assert_eq!((got.channels(), got.end), (usize::from(channels), Some(samples)), "{own:?}");
        assert_eq!(got.found.recordings[0].tracks[0].amount, Some(Amount::Stated(samples)), "{own:?}");
        assert_eq!(got.found.recordings[0].start, None, "{own:?}");
    }
}

#[test]
fn settings_that_make_no_sound_are_refused() {
    let error = raw(&[0; 100], &RawSettings { rate: Hz::new(0), ..RawSettings::default() }).expect_err("no rate");
    assert!(error.contains("rate"), "{error}");
}
