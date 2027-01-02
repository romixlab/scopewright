//! The samples of a series as the store holds them, read back from raw IQ and from SigMF (FILE-25).

use crate::series::{asked, record, session, shape};
use crate::{RATE, START, chosen, on, origin, previewed};
use core::ops::ControlFlow;
use serde_json::Value;
use std::path::Path;
use sw_api_types::TrackRef;
use sw_capture::{Captures, Tick, TickSpan, TrackHints};
use sw_data::import::Importer;
use sw_describe::Describers;
use sw_export::{ExportError, Modules, Ready, WriteError, offers, open, ready};
use sw_exports_api::{ExportKind, ExportShown, ExportWhatOwned};
use sw_sound_import_testkit::take_in;
use sw_sound_testkit::Clip;
use ww_si::Magnitude;
use ww_tape::Element;

/// Samples a second: one each millisecond.
const SLOW: u32 = 1_000;
/// Nanoseconds from a sample to the next.
const PERIOD_NS: i64 = 1_000_000;
/// Samples of a recording of many chunks.
const MANY: i32 = 300_000;

/// The export of `what` in format `id` to `path`.
fn prepared(captures: &Captures, what: &ExportWhatOwned, (id, path): (&str, &Path)) -> Ready {
    let opened = open(captures, what, &origin(), &Describers::default()).expect("samples");
    ready(opened, chosen(id, ""), path).expect("the format takes it")
}

/// The files of a folder, sorted.
fn files(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("the folder");
    let mut names: Vec<_> = entries.map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// The samples of the raw file of `what`, and what was said of it before.
fn raw(captures: &Captures, what: &ExportWhatOwned) -> (Vec<u8>, String) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("take 1.iq");
    let ready = prepared(captures, what, ("iq", &path));
    let losses = ready.losses().join("\n");
    ready.write(&[], &on).expect("written");
    assert_eq!(files(dir.path()), ["take 1.iq"]);
    (std::fs::read(path).expect("the samples"), losses)
}

/// A SigMF recording as it is read back.
struct Sigmf {
    data: Vec<u8>,
    meta: Value,
    losses: String,
}

impl Sigmf {
    fn of(captures: &Captures, what: &ExportWhatOwned) -> Self {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("take 1.sigmf-data");
        let ready = prepared(captures, what, ("sigmf", &path));
        let losses = ready.losses().join("\n");
        ready.write(&[], &on).expect("written");
        assert_eq!(files(dir.path()), ["take 1.sigmf-data", "take 1.sigmf-meta"], "one name for both");
        let meta = std::fs::read(dir.path().join("take 1.sigmf-meta")).expect("the description");
        Self {
            data: std::fs::read(path).expect("the samples"),
            meta: serde_json::from_slice(&meta).expect("JSON"),
            losses,
        }
    }

    fn datatype(&self) -> &str {
        self.meta["global"]["core:datatype"].as_str().expect("a type")
    }

    /// Where each unbroken stretch starts: its first sample in the file, and among all, those not recorded too.
    fn stretches(&self) -> Vec<(u64, u64)> {
        let number = |capture: &Value, name: &str| capture[name].as_u64().expect("a number");
        let of = |capture: &Value| (number(capture, "core:sample_start"), number(capture, "core:global_index"));
        self.meta["captures"].as_array().expect("a list").iter().map(of).collect()
    }
}

/// `numbers` as a file holds them.
fn bytes(numbers: &[i16]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

/// Shows `run` of `track` from tick `from` for `periods` alone, so that it hides no other run.
fn show(captures: &Captures, track: TrackRef, from: i64, periods: i64) {
    let span = TickSpan::new(Tick(from), Tick(from + periods * PERIOD_NS)).expect("in order");
    captures.show_over(track.run, &[track.track], (captures.clock().key(), span)).expect("shown");
}

#[test]
fn complex_samples_read_back_across_a_gap() {
    let captures = session();
    let shape = shape(1, Element::ComplexI16, SLOW, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, -1, 2, -2, 3, -3]), (10 * PERIOD_NS, &[4, -4, 5, -5])]);
    let what = asked(track, None, &[]);
    let samples = bytes(&[1, -1, 2, -2, 3, -3, 4, -4, 5, -5]);

    let sigmf = Sigmf::of(&captures, &what);
    assert_eq!(sigmf.data, samples);
    assert_eq!(
        (sigmf.datatype(), sigmf.stretches()),
        ("ci16_le", vec![(0, 0), (3, 10)]),
        "the gap is in the description"
    );
    assert_eq!(sigmf.meta["global"]["core:sample_rate"].as_f64(), Some(1000.0));
    assert_eq!(sigmf.meta["global"]["core:num_channels"], 1, "I and Q are one channel");
    assert!(!sigmf.losses.contains("not recorded"), "{}", sigmf.losses);

    let (data, losses) = raw(&captures, &what);
    assert_eq!(data, samples);
    assert!(losses.contains("7 samples were not recorded"), "told before it is written: {losses}");
}

#[test]
fn real_samples_of_many_chunks_read_back_one_by_one() {
    let captures = session();
    let shape = shape(1, Element::F32, SLOW, Magnitude::ONE);
    let samples: Vec<f32> = (0..MANY).map(|n| n as f32 / 8.0).collect();
    let track = record::<f32>(&captures, &shape, &[(0, &samples)]);
    let what = asked(track, None, &[]);
    let sigmf = Sigmf::of(&captures, &what);
    let read: Vec<f32> = sigmf.data.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
    assert!(read == samples, "{} of {} samples", read.len(), samples.len());
    assert_eq!((sigmf.datatype(), sigmf.stretches()), ("rf32_le", vec![(0, 0)]));
    let (data, losses) = raw(&captures, &what);
    assert!(data == sigmf.data, "the same samples: {} bytes", data.len());
    assert!(losses.contains("sample rate") && !losses.contains("not recorded"), "{losses}");
}

#[test]
fn a_span_and_a_run_are_cut_out_of_several() {
    let captures = session();
    let shape = shape(1, Element::I16, SLOW, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, 2, 3, 4, 5])]);
    let later = record::<i16>(&captures, &shape, &[(100 * PERIOD_NS, &[6, 7, 8, 9])]);
    assert_eq!(later.track, track.track, "one lane");
    show(&captures, track, 0, 5);
    show(&captures, later, 100 * PERIOD_NS, 4);

    let both = Sigmf::of(&captures, &asked(track, None, &[]));
    assert_eq!(
        (both.data, both.meta["captures"].as_array().map(Vec::len)),
        (bytes(&[1, 2, 3, 4, 5, 6, 7, 8, 9]), Some(2))
    );

    let span = (3 * PERIOD_NS, 102 * PERIOD_NS);
    let part = Sigmf::of(&captures, &asked(track, Some(span), &[]));
    assert_eq!((part.stretches(), part.data), (vec![(0, 0), (2, 97)], bytes(&[4, 5, 6, 7])));

    let second = (100 * PERIOD_NS, 104 * PERIOD_NS);
    let alone = asked(track, Some(second), &[]);
    let run = Sigmf::of(&captures, &alone);
    assert_eq!((run.stretches(), run.data), (vec![(0, 0)], bytes(&[6, 7, 8, 9])), "the second run alone");
    let (data, losses) = raw(&captures, &alone);
    assert_eq!(data, bytes(&[6, 7, 8, 9]));
    assert!(!losses.contains("not recorded"), "{losses}");
}

/// A file opened into the session counts on a clock of its own, which the session's is shifted from.
#[test]
fn runs_on_shifted_clocks_keep_their_place() {
    let captures = session();
    let dir = tempfile::tempdir().expect("a scratch folder");
    let clip = |nonce: u64, samples: &[i64], at: Tick| {
        let path = dir.path().join(format!("{nonce}.wav"));
        Clip { rate: RATE, bytes: 2 }.wav(&path, samples).expect("the clip written");
        let taken = take_in(&Importer::in_place(), &captures, nonce, &path, ("tones.wav", at)).expect("the clip on a track");
        let place = captures.place_of(taken.run).expect("readable").expect("a place").at;
        assert_ne!(place.zero().0, 0, "its clock is not the session's");
        taken
    };
    let first = clip(1, &[100, -100, 200, -200], START);
    // a second later
    let later = clip(2, &[300, -300, 400], Tick(START.0 + 1_000_000_000));
    assert_eq!(later.track, first.track, "one lane");
    // each over its own time, so that neither hides the other
    for taken in [&first, &later] {
        captures.show_over(taken.run, &[taken.track], (captures.clock().key(), taken.span)).expect("shown");
    }
    let track = TrackRef { run: first.run, track: first.track };

    let whole = Sigmf::of(&captures, &asked(track, None, &[]));
    assert_eq!(whole.data, bytes(&[100, -100, 200, -200, 300, -300, 400]));
    assert_eq!((whole.datatype(), whole.stretches()), ("ri16_le", vec![(0, 0), (4, u64::from(RATE))]));

    // from the third sample of the first to the second of the later one
    let period = 1_000_000_000 / i64::from(RATE);
    let span = (START.0 + 2 * period, START.0 + 1_000_000_000 + 2 * period);
    let part = Sigmf::of(&captures, &asked(track, Some(span), &[]));
    assert_eq!(part.data, bytes(&[200, -200, 300, -300]));
    assert_eq!(part.stretches(), [(0, 0), (2, u64::from(RATE) - 2)]);
}

#[test]
fn one_complex_channel_of_two_goes_out_alone() {
    let captures = session();
    let shape = shape(2, Element::ComplexI16, SLOW, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, 2, 10, 20, 3, 4, 30, 40])]);
    let second = Sigmf::of(&captures, &asked(track, None, &[1]));
    assert_eq!(second.data, bytes(&[10, 20, 30, 40]));
    assert_eq!(second.meta["global"]["core:num_channels"], 1);
    let both = Sigmf::of(&captures, &asked(track, None, &[]));
    assert_eq!(both.data, bytes(&[1, 2, 10, 20, 3, 4, 30, 40]));
    assert_eq!(both.meta["global"]["core:num_channels"], 2);
}

#[test]
fn samples_of_two_scales_go_out_as_doubles() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let shape = shape(1, Element::I16, SLOW, Magnitude::ONE);
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    series.push_samples(&[2_i16]).expect("written");
    series.rescale(Magnitude::new(1, 1, 0, -2, 0)).expect("rescaled");
    series.push_samples(&[4_i16]).expect("written");
    drop(series);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let sigmf = Sigmf::of(&captures, &asked(TrackRef { run, track }, None, &[]));
    assert_eq!(sigmf.datatype(), "rf64_le");
    assert_eq!(sigmf.data, [2.0_f64.to_le_bytes(), 1.0_f64.to_le_bytes()].concat());
    assert!(sigmf.losses.contains("rounded"), "{}", sigmf.losses);
}

#[test]
fn an_error_leaves_neither_file() {
    let captures = session();
    let shape = shape(1, Element::ComplexI16, SLOW, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, -1, 2, -2])]);
    let what = asked(track, None, &[]);
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("take.sigmf-data");

    let stop = |_: sw_export::Progress| ControlFlow::Break(());
    let ended = prepared(&captures, &what, ("sigmf", &path)).write(&[], &stop);
    assert!(matches!(ended, Err(WriteError::Export(ExportError::Stopped))), "{ended:?}");
    assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));

    let meta = dir.path().join("take.sigmf-meta");
    std::fs::write(&meta, "kept").expect("written");
    let ended = prepared(&captures, &what, ("sigmf", &path)).write(&[], &on);
    assert!(matches!(&ended, Err(WriteError::Export(ExportError::Exists(there))) if *there == meta), "{ended:?}");
    assert_eq!(files(dir.path()), ["take.sigmf-meta"], "the samples do not stand without their description");
    assert_eq!(std::fs::read_to_string(&meta).expect("text"), "kept");
}

/// The extensions an agent may name are those of the files the format writes.
#[test]
fn a_file_beside_the_first_is_one_of_the_format() {
    let captures = session();
    let shape = shape(1, Element::I16, SLOW, Magnitude::ONE);
    let what = asked(record::<i16>(&captures, &shape, &[(0, &[1])]), None, &[]);
    for id in ["sigmf", "iq"] {
        let format = chosen(id, "");
        let ready = prepared(&captures, &what, (id, &Path::new("take").with_extension(format.extension())));
        for file in ready.targets() {
            let extension = file.extension().and_then(|extension| extension.to_str());
            assert_eq!(extension, Some(format.extension_of(file)), "{id}");
        }
        assert_eq!(format.extension_of(Path::new("take.txt")), format.extension());
    }
}

#[test]
fn what_a_format_does_not_take_is_told_with_the_reason() {
    let modules = Modules::built_in().expect("built in");
    let off = |captures: &Captures, track: TrackRef, id: &str| -> Option<String> {
        let id = format!("{}/{id}", sw_export::BUILT_IN);
        let listed = offers(&modules, captures, track.track);
        let mut series = listed.iter().filter(|offer| offer.kind == ExportKind::Series);
        let offer = series.find(|offer| offer.format.as_str() == id).unwrap_or_else(|| panic!("{id} among {listed:?}"));
        offer.off.as_ref().map(|why| why.as_str().to_owned())
    };
    let shape = |element| shape(1, element, SLOW, Magnitude::ONE);
    let (bits, long, short) = (session(), session(), session());
    let track = record::<bool>(&bits, &shape(Element::Bool), &[(0, &[true, false])]);
    for id in ["sigmf", "iq"] {
        assert!(off(&bits, track, id).is_some_and(|why| why.contains("booleans")), "{id}");
    }
    let track = record::<i64>(&long, &shape(Element::I64), &[(0, &[1, 2])]);
    assert!(off(&long, track, "sigmf").is_some_and(|why| why.contains("64-bit integers")));
    assert_eq!(off(&long, track, "iq"), None);
    let track = record::<i16>(&short, &shape(Element::I16), &[(0, &[1, 2])]);
    assert_eq!((off(&short, track, "sigmf"), off(&short, track, "iq")), (None, None));
}

#[test]
fn the_preview_says_what_the_files_will_hold() {
    let captures = session();
    let shape = shape(1, Element::ComplexI16, SLOW, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, -1, 2, -2]), (10 * PERIOD_NS, &[3, -3])]);
    for id in ["sigmf", "iq"] {
        let shown = previewed(&captures, &asked(track, None, &[]), &chosen(id, ""));
        assert_eq!(shown.shown, ExportShown::Nothing);
        let fact = |name: &str| shown.says_file.iter().find(|fact| fact.name.as_str() == name).map(|fact| fact.value.as_str());
        assert_eq!((fact("Samples"), fact("Size")), (Some("3"), Some("12")), "{id}: {shown:?}");
    }
}

#[test]
fn a_span_that_ends_at_a_sample_leaves_it_out_where_a_period_is_no_whole_tick() {
    let captures = session();
    // 62500 / 3 ns a sample: the ticks are 0, 20833, 41666 and 62500.
    let shape = shape(1, Element::I16, 48_000, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, 2, 3, 4])]);
    let (data, losses) = raw(&captures, &asked(track, Some((20_000, 62_500)), &[]));
    assert_eq!(data, bytes(&[2, 3]));
    assert!(!losses.contains("not recorded"), "no frame is missing: {losses}");
}
