//! The look at an export before it is written shows what the file will be, each format in its own way (FILE-15).

use crate::{Bench, RATE, SAMPLES, chosen, frames, levels, on, previewed, write};
use sw_capture::Captures;
use sw_describe::Describers;
use sw_export::{Chosen, open};
use sw_session_api::{EXPORT_WAVE_POINTS_MAX, ExportPreviewOwned, ExportShown, ExportWhatOwned, SeriesExportOwned};
use ww_api::prelude::MaxLen;

/// The file `format` writes of `what`.
fn file(captures: &Captures, what: &ExportWhatOwned, format: Chosen) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("whole");
    let opened = open(captures, what, &crate::origin(), &Describers::default()).expect("opened");
    write(opened, format, &path, &on).expect("written");
    std::fs::read(path).expect("the file")
}

/// Checks that the look at `what` as `id` is the start of the file, and that nothing else is shown of it.
fn starts_the_file(captures: &Captures, what: &ExportWhatOwned, id: &str) {
    let shown = previewed(captures, what, &chosen(id, ""));
    assert_eq!(shown.shown, ExportShown::Text, "{id}");
    assert!(shown.rows.is_empty(), "{id}: no rows of a table beside the text");
    let whole = String::from_utf8(file(captures, what, chosen(id, ""))).expect("text");
    let text = shown.text.as_str();
    assert!(text.lines().count() > 1, "{id}: {text}");
    for (line, (seen, written)) in text.lines().zip(whole.lines()).enumerate() {
        assert_eq!(seen, written, "{id}, line {line}");
    }
}

/// The samples of the clip of `bench`.
fn samples(bench: &Bench) -> ExportWhatOwned {
    ExportWhatOwned::Series(SeriesExportOwned { track: bench.track, span: None, channels: MaxLen::default() })
}

/// The value of the fact `name` of the file.
fn says<'a>(shown: &'a ExportPreviewOwned, name: &str) -> &'a str {
    let fact = shown.says_file.iter().find(|fact| fact.name.as_str() == name);
    fact.unwrap_or_else(|| panic!("{name} among {:?}", shown.says_file)).value.as_str()
}

#[test]
fn a_text_format_shows_the_first_lines_of_its_file() {
    let bench = Bench::new(2);
    starts_the_file(&bench.captures, &samples(&bench), "json");
    let (captures, pin) = levels::one_pin();
    starts_the_file(&captures, &levels::levels(&[pin], None), "vcd");
    let (captures, buses) = frames::two_buses();
    starts_the_file(&captures, &frames::frames(&buses, None), "candump");
}

#[test]
fn a_sound_shows_its_length_its_waveform_and_the_size_the_file_gets() {
    let bench = Bench::new(2);
    let shown = previewed(&bench.captures, &samples(&bench), &chosen("wav", ""));
    assert_eq!(shown.shown, ExportShown::Sound);
    assert!(shown.rows.is_empty() && shown.text.is_empty());
    assert_eq!(says(&shown, "Rate"), RATE.to_string());
    let size = file(&bench.captures, &samples(&bench), chosen("wav", "")).len();
    assert_eq!(says(&shown, "Size"), size.to_string(), "of {SAMPLES} samples a channel");
    let names: Vec<_> = shown.waves.iter().map(|wave| wave.name.as_str()).collect();
    assert_eq!(names, ["Left", "Right"]);
    for wave in shown.waves.iter() {
        assert!((1..=EXPORT_WAVE_POINTS_MAX).contains(&wave.points.len()));
        let whole = wave.points.iter().any(|point| point.most > 100 && point.least < -100);
        assert!(whole, "the tone fills the height: {:?}", wave.points);
    }
}

#[test]
fn arrays_show_their_shape_and_the_first_values() {
    let bench = Bench::new(2);
    let shown = previewed(&bench.captures, &samples(&bench), &chosen("npz", ""));
    assert_eq!(shown.shown, ExportShown::Arrays);
    assert!(
        shown.says_file.iter().any(|fact| fact.value.contains(&SAMPLES.to_string())),
        "the shape: {:?}",
        shown.says_file
    );
    assert!(!shown.rows.is_empty(), "the first values");
}

#[test]
fn a_table_shows_as_a_table() {
    let bench = Bench::new(1);
    for id in ["csv", "tsv", "xlsx"] {
        let shown = previewed(&bench.captures, &samples(&bench), &chosen(id, ""));
        assert_eq!(shown.shown, ExportShown::Table, "{id}");
        assert!(!shown.rows.is_empty() && shown.text.is_empty(), "{id}");
    }
}
