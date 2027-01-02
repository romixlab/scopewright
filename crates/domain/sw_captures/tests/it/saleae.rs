//! Exports of Logic 2, read by the reader of the app.

use crate::made::{ANALOG_CSV, DIGITAL_CSV, analog, analog_runs, digital, digital_runs};
use crate::recorded::{bank, conditions, known, labels, left_out, levels, names, notes, period, read, refused, unit, volts};
use sw_captures::SALEAE;
use sw_items::logic::LOGIC_MARK_LABEL;

#[test]
fn a_binary_file_without_a_rate_has_each_change_exactly() {
    // changes on multiples of 500 ns
    let file = digital(1, (0.0, 4e-6), &[1e-6, 2.5e-6]);
    let whole = read(SALEAE, "digital_3.bin", &file).expect("it reads");
    assert_eq!(labels(&whole), ["logic:3", LOGIC_MARK_LABEL]);
    assert_eq!(bank(&whole, "logic:3"), (0, vec!["digital_3".to_owned()]));
    assert_eq!(levels(&whole, "logic:3"), ["0:1 1000:0 2500:1"]);
    assert_eq!(known(&whole, "logic:3"), [(0, 4_000)]);
    assert_eq!(names(&whole), (vec![(3, "digital_3".to_owned())], (0, 4_000)));
    assert_eq!((left_out(&whole), notes(&whole)), (vec![], vec![]));
}

#[test]
fn a_binary_file_with_a_rate_keeps_it_and_its_pauses() {
    let file = digital_runs(&[(0, 1e6, (0.0, 4e-6), &[1e-6]), (1, 1e6, (1e-3, 1.002e-3), &[])]);
    let whole = read(SALEAE, "reset.bin", &file).expect("it reads");
    assert_eq!(bank(&whole, "logic:0").0, 1_000, "a change lies somewhere in the sample before it is seen");
    assert_eq!(levels(&whole, "logic:0"), ["0:0 1000:1 4000:x 1000000:1"]);
    assert_eq!(names(&whole).0, [(0, "reset".to_owned())]);
}

/// A bank has changes and no samples, so its reader says how the channels were sampled.
#[test]
fn a_digital_file_says_its_length_and_its_rate() {
    let sampled = |rate: f64, length: f64| vec![("sample rate", rate, "Hz"), ("length", length, "s")];
    // the changes lie on multiples of 500 ns, and the file says no rate
    let file = digital(1, (0.0, 4e-6), &[1e-6, 2.5e-6]);
    let whole = read(SALEAE, "digital_3.bin", &file).expect("it reads");
    assert_eq!(conditions(&whole), sampled(2e6, 4e-6));
    // 4 us and 2 us, without the pause between them
    let file = digital_runs(&[(0, 1e6, (0.0, 4e-6), &[1e-6]), (1, 1e6, (1e-3, 1.002e-3), &[])]);
    let whole = read(SALEAE, "reset.bin", &file).expect("it reads");
    assert_eq!(conditions(&whole), sampled(1e6, 6e-6));
}

#[test]
fn a_binary_file_of_an_analog_channel_is_a_curve_in_volts() {
    // a device with 2 MHz, of which every second sample is in the file
    let file = analog(0.0, 2_000_000, 2, &[3.25, 3.5, -1.0]);
    let whole = read(SALEAE, "analog_0.bin", &file).expect("it reads");
    assert_eq!(labels(&whole), ["analog_0"]);
    assert_eq!(period(&whole, "analog_0"), (1_000, 1));
    assert_eq!(volts(&whole, "analog_0"), [(0, vec![3.25, 3.5, -1.0])]);
    assert_eq!(unit(&whole, "analog_0").as_deref(), Some("units::Volt"));

    let file = analog_runs(&[(0.0, &[1.0, 2.0]), (1e-3, &[3.0])]);
    let whole = read(SALEAE, "VCC.bin", &file).expect("it reads");
    assert_eq!(volts(&whole, "VCC"), [(0, vec![1.0, 2.0]), (1_000_000, vec![3.0])]);
}

#[test]
fn a_cut_file_gives_the_samples_before_its_end() {
    let file = analog(0.0, 1_000_000, 1, &[1.0, 2.0, 3.0]);
    let whole = read(SALEAE, "analog_0.bin", &file[..file.len() - 5]).expect("it reads");
    assert_eq!(volts(&whole, "analog_0"), [(0, vec![1.0])]);
    assert!(left_out(&whole)[0].starts_with("The file ends before the samples"), "{:?}", left_out(&whole));
}

#[test]
fn a_change_that_goes_back_is_told_and_keeps_its_level() {
    let file = digital_runs(&[(0, 1e6, (0.0, 4e-6), &[2e-6, 1e-6, f64::NAN])]);
    let whole = read(SALEAE, "digital_0.bin", &file).expect("it reads");
    // three changes at one time leave the level turned
    assert_eq!(levels(&whole, "logic:0"), ["0:0 2000:1"]);
    assert!(
        notes(&whole).iter().any(|note| note.ends_with("past the end of the capture: 2.")),
        "{:?}",
        notes(&whole)
    );
}

#[test]
fn a_digital_csv_file_has_a_lane_of_all_its_channels() {
    let whole = read(SALEAE, "digital.csv", DIGITAL_CSV.as_bytes()).expect("it reads");
    assert_eq!(labels(&whole), ["logic:0-1", LOGIC_MARK_LABEL]);
    assert_eq!(bank(&whole, "logic:0-1"), (0, vec!["SDA".to_owned(), "SCL".to_owned()]));
    assert_eq!(levels(&whole, "logic:0-1"), ["0:1 1000:0", "0:1 2500:0"]);
    assert_eq!(known(&whole, "logic:0-1"), [(0, 3_500)], "the last row lasts a step");
    assert_eq!(names(&whole).0, [(0, "SDA".to_owned()), (1, "SCL".to_owned())]);
    assert!(notes(&whole)[0].contains("count from its trigger"), "{:?}", notes(&whole));
}

#[test]
fn a_level_that_the_file_does_not_know_is_not_known() {
    let file = "Time [s],A,B\n0,X,1\n0.000002,1,1\n0.000003,0,X\n0.000004,0,0\n";
    let whole = read(SALEAE, "digital.csv", file.as_bytes()).expect("it reads");
    assert_eq!(levels(&whole, "logic:0-1"), ["2000:1 3000:0", "0:1 3000:x 4000:0"], "none is shown as low instead");
    assert_eq!(notes(&whole), [""; 0]);
}

/// Changes of a nanosecond apart, over an hour: as samples they would be too many for any lane.
#[test]
fn a_long_file_keeps_the_time_of_each_change() {
    let file = digital(0, (0.0, 3_600.0), &[7e-9, 8e-9, 3_599.0]);
    let whole = read(SALEAE, "digital_0.bin", &file).expect("it reads");
    assert_eq!(levels(&whole, "logic:0"), ["0:0 7:1 8:0 3599000000000:1"]);
    assert_eq!(notes(&whole), [""; 0]);
}

#[test]
fn a_lane_of_many_channels_has_the_name_of_each() {
    let names: Vec<String> = (0..40).map(|channel| format!("net {channel}")).collect();
    let row = |at: &str, level: &str| format!("{at},{}\n", vec![level; names.len()].join(","));
    let file = [format!("Time [s],{}\n", names.join(",")), row("0", "0"), row("0.000001", "1")].concat();
    let whole = read(SALEAE, "digital.csv", file.as_bytes()).expect("it reads");
    assert_eq!(labels(&whole), ["logic:0-39"], "a mark has no room for so many");
    assert_eq!(bank(&whole, "logic:0-39").1, names);
    assert_eq!(levels(&whole, "logic:0-39"), vec!["0:0 1000:1"; names.len()]);
}

#[test]
fn an_analog_csv_file_is_a_curve_for_each_column() {
    let whole = read(SALEAE, "analog.csv", ANALOG_CSV.as_bytes()).expect("it reads");
    assert_eq!(labels(&whole), ["VCC", "VIO"]);
    assert_eq!(period(&whole, "VIO"), (1_000_000, 1));
    assert_eq!(volts(&whole, "VIO"), [(0, vec![1.8, 1.7, 1.6])]);
}

#[test]
fn a_damaged_line_is_left_out_and_counted() {
    let file = ANALOG_CSV.replace("0,0.001000,3.2,1.7\n", "0,0.001000,3.2,1.7\nnothing,here\n0,0.000500,9,9\n");
    let whole = read(SALEAE, "analog.csv", file.as_bytes()).expect("it reads");
    assert_eq!(volts(&whole, "VIO"), [(0, vec![1.8, 1.7, 1.6])]);
    assert_eq!(
        left_out(&whole),
        [
            "Damaged lines, without a time or a value for each channel: 1.",
            "Lines whose time is not behind that of the line before: 1."
        ]
    );
}

#[test]
fn a_file_of_logic_2_itself_is_refused_with_the_export_that_works() {
    for (name, bytes) in [("Session 0.sal", &b"PK\x03\x04anything"[..]), ("Session 0.SAL", b"{}")] {
        let refused = refused(SALEAE, name, bytes);
        assert!(refused.contains("Export Raw Data") && refused.contains("Binary or CSV"), "{refused}");
    }
}

#[test]
fn exports_that_are_not_read_say_which_ones_are() {
    for (name, file, why) in [
        ("a.csv", "Time [s],A,Time [s],B\n0,1,0,1\n", "more than one column"),
        ("a.csv", "Time [s],A\n2026-01-01T00:00:00.0+00:00,1\n", "ISO 8601"),
        ("a.csv", "name,type,start_time,duration\n\"I2C\",\"start\",0.1,0.2\n", "does not name the columns"),
        ("a.csv", "", "does not name the columns"),
        ("a.bin", "<SALEAE>\u{9}\0\0\0\0\0\0\0", "version 9"),
    ] {
        let refused = refused(SALEAE, name, file.as_bytes());
        assert!(refused.contains(why), "{why}: {refused}");
    }
}
