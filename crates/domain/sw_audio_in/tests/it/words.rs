//! Values in the panel's words.

use eventfull_audio_in::{ChangeKind, Container, Format, Gain, ProbeCause, Probed, Rate};
use exact_units::Count;
use exact_units::Nanos;
use sw_audio_in::words;

#[test]
fn counts_and_rates_group_their_digits() {
    assert_eq!(words::grouped(0), "0");
    assert_eq!(words::grouped(960), "960");
    assert_eq!(words::grouped(1_920), "1 920");
    assert_eq!(words::grouped(28_800_000), "28 800 000");
    assert_eq!(words::rate(Rate::new(44_100)), "44 100 Hz");
}

#[test]
fn a_format_is_written_as_the_probe_table_and_the_list_write_it() {
    let format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

    assert_eq!(words::shape(&format), "2 ch int 24/32 0x3");
    assert_eq!(words::format(&format), "96000 Hz 2 ch int 24/32 0x3");
}

#[test]
fn gains_and_drifts_take_a_true_minus() {
    assert_eq!(words::gain(Gain::try_new(-12.0).expect("finite")), "\u{2212}12 dB");
    assert_eq!(words::gain(Gain::try_new(0.0).expect("finite")), "0 dB");
    assert_eq!(words::gain(Gain::try_new(-3.5).expect("finite")), "\u{2212}3.5 dB");
    assert_eq!(words::signed(-192.24, 1), "\u{2212}192.2");
    assert_eq!(words::signed(-0.04, 1), "0.0", "no minus before a zero");
}

#[test]
fn a_takes_length_is_minutes_seconds_and_hundredths() {
    let rate = Rate::new(96_000);

    assert_eq!(words::length(0, rate), "0:00.00");
    assert_eq!(words::length(28_803_840, rate), "5:00.04");
    assert_eq!(words::length(18_007_680, rate), "3:07.58");
}

#[test]
fn a_usb_location_path_is_cut_to_its_tail() {
    let full = "usb:1397:0507@PCIROOT(0)#PCI(0103)#PCI(0000)#USBROOT(0)-7";

    assert_eq!(words::usb_tail(full), "usb:1397:0507@\u{2026}USBROOT(0)-7");
    assert_eq!(words::usb_tail("usb:1397:0507"), "usb:1397:0507");
    assert_eq!(words::usb_tail("usb:1397:0507@1-7"), "usb:1397:0507@1-7");
}

#[test]
fn periods_and_probe_times_read_as_the_panel_writes_them() {
    let taken = Nanos::new(1_797_775_331_000_000_000);

    assert_eq!(words::millis(Nanos::new(10_000_000)), "10 ms");
    assert_eq!(words::millis(Nanos::new(2_500_000)), "2.5 ms");
    assert_eq!(words::time_of_day(taken), "14:02:11 UTC");
    let once = Probed { taken, cause: ProbeCause::First, count: Count::new(1) };
    assert_eq!(words::probed(&once), "probed once, 14:02:11 UTC");
    let again = Probed {
        taken,
        cause: ProbeCause::Changed { kind: ChangeKind::Device },
        count: Count::new(3),
    };
    assert!(
        words::probed(&again).starts_with("probed 3 times, last after the system told "),
        "{}",
        words::probed(&again)
    );
}
