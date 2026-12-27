//! The spectrum of a sound as files: read back they hold every bin and level the engine gives, exactly (FILE-15).
//!
//! `UPDATE_SNAPSHOTS=1` writes the golden file from what the export gives.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod arrow;
mod datasets;
mod frames;
mod items;
mod levels;
mod previews;
mod series;

use calamine::{Data, Reader as _, Xlsx};
use core::ops::ControlFlow;
use std::path::{Path, PathBuf};
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_capture::{Captures, Tick};
use sw_describe::Describers;
use sw_export::api::{ColumnOwned, DataOwned, Kind, Role, ShapeOwned, TrackOwned};
use sw_export::{
    Asked, Cell, Chosen, ExportError, Layers, Modules, OpenError, Opened, Origin, Rows, Source, SourceError, WriteError, open, preview,
    ready, text, text_format,
};
use sw_session_api::{
    EXPORT_TEXT_MAX, ExportPreviewOwned, ExportRefused, ExportWhatOwned, FFT_MAX, FFT_MIN, SpectrumExportOwned, SpectrumWindow,
};
use sw_sound::{SoundFile, SpectrumSettings, WindowKind};
use sw_sound_testkit::Clip;
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Index;
use ww_si::{Bytes, Count, Nanos};

/// The clip's rate, in hertz.
const RATE: u32 = 8_000;
/// The clip's samples a channel.
const SAMPLES: usize = 4_000;
/// Where the clip starts on the session's clock.
const START: Tick = Tick(2_000_000_000);

/// What the commands call the CSV of the module that is part of the app.
const BUILT_IN_CSV: &str = "tech.vhrd.scopewright/csv";
/// Numbers of one decimal, as a call gives the setting.
const ONE_DECIMAL: &str = r#"{"eventfull.values": {"decimals": 1}}"#;

/// The app's own format `id` with `settings`.
fn chosen(id: &str, settings: &str) -> Chosen {
    let modules = Modules::built_in().expect("built in");
    let layers = Layers { export: settings, ..Layers::default() };
    modules.choose(&format!("{}/{id}", sw_export::BUILT_IN), &layers).expect("a format")
}

/// The format of the clipboard.
fn clipboard() -> Chosen {
    text_format(&Modules::built_in().expect("built in"), &Layers::default()).expect("a format")
}

/// Where the exports of these tests are from.
fn origin() -> Origin {
    Origin {
        project: "Tones".to_owned(),
        file: Some("tones.wav".to_owned()),
        app: "0.0.0".to_owned(),
        ..Origin::default()
    }
}

/// Checks that `what` of `captures` is refused for its tracks.
fn refused(captures: &Captures, what: &ExportWhatOwned) {
    let why = open(captures, what, &origin(), &Describers::default()).err();
    assert!(matches!(why, Some(OpenError::Refused(ExportRefused::WrongTrack))), "{what:?}: {why:?}");
}

/// The look at `what` of `captures` in `format`.
fn previewed(captures: &Captures, what: &ExportWhatOwned, format: &Chosen) -> ExportPreviewOwned {
    let (origin, describers) = (origin(), Describers::default());
    let asked = Asked { captures, what, origin: &origin, describers: &describers };
    preview(asked, format).expect("a preview")
}

/// Writes `opened` in `format` to `path`, also over a file there.
fn write(opened: Opened, format: Chosen, path: &Path, pace: sw_export::Pace<'_>) -> Result<(), WriteError> {
    ready(opened, format, path)?.write(&[path.to_owned()], pace)
}

/// A session that holds a clip of `channels` tones, each at half of full scale, and what exports its spectrum.
struct Bench {
    captures: Captures,
    track: TrackRef,
    dir: tempfile::TempDir,
}

impl Bench {
    fn new(channels: u16) -> Self {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("tones.wav");
        // Whole periods of 1 kHz and 2 kHz in 8 samples: values the arithmetic of every machine agrees on.
        let tones: [[i64; 8]; 2] = [
            [0, 11585, 16384, 11585, 0, -11585, -16384, -11585],
            [0, 16384, 0, -16384, 0, 16384, 0, -16384],
        ];
        let samples: Vec<i64> = (0..SAMPLES)
            .flat_map(|k| (0..usize::from(channels)).map(move |channel| tones[channel % 2][k % 8]))
            .collect();
        Clip { rate: RATE, bytes: 2 }.wav_channels(&path, channels, &samples).expect("the clip written");
        let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let run = capture.id();
        let mut file = SoundFile::open_path(&path).expect("the clip opens");
        let track = sw_sound::write(&mut capture, &mut file, "tones.wav", START).expect("the clip on a track").track;
        capture.close().expect("the run closed");
        captures.show(run).expect("the run on the timeline");
        Self { captures, track: TrackRef { run, track }, dir }
    }

    /// The spectrum of all of the clip over an FFT of `fft` points, of `channels`.
    fn asked(&self, fft: u32, channels: &[u16]) -> SpectrumExportOwned {
        let channels = channels.iter().map(|channel| Index::new(*channel)).collect();
        SpectrumExportOwned {
            track: self.track,
            span: None,
            fft: Count::new(fft),
            window: SpectrumWindow::Hann,
            channels: MaxLen::new(channels).expect("a few channels"),
        }
    }

    fn try_open(&self, asked: SpectrumExportOwned) -> Result<Opened, OpenError> {
        open(&self.captures, &ExportWhatOwned::Spectrum(asked), &origin(), &Describers::default())
    }

    fn open(&self, fft: u32, channels: &[u16]) -> Opened {
        self.try_open(self.asked(fft, channels)).expect("a spectrum")
    }

    /// The look at the spectrum over 64 points in `format`.
    fn preview(&self, format: &Chosen) -> ExportPreviewOwned {
        previewed(&self.captures, &ExportWhatOwned::Spectrum(self.asked(64, &[])), format)
    }

    /// The same spectrum as the engine gives it: hertz and levels, a row per bin.
    fn engine(&self, fft: u32) -> Vec<Vec<f64>> {
        let settings = SpectrumSettings {
            fft: Count::new(fft),
            window: WindowKind::Hann,
            ..SpectrumSettings::default()
        };
        let span = sw_capture::TickSpan::new(Tick(0), Tick(10_000_000_000)).expect("in order");
        let parts = sw_jobs::series::shown_over(&self.captures, self.track.track, span).expect("read");
        let spectrum = sw_sound::spectrum(&self.captures, self.track.track, &parts, settings).expect("computed");
        let row = |bin: usize| {
            let levels = spectrum.channels.iter().map(|powers| sw_sound::level(powers[bin]));
            core::iter::once(spectrum.frequency(bin)).chain(levels).collect()
        };
        (0..spectrum.channels[0].len()).map(row).collect()
    }

    /// Writes the spectrum over 256 points as `id` to a file of its own.
    fn written(&self, id: &str) -> PathBuf {
        let path = self.dir.path().join(format!("spectrum.{id}"));
        write(self.open(256, &[]), chosen(id, ""), &path, &on).expect("written");
        path
    }

    /// The files in the bench's folder, sorted.
    fn files(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.dir.path()).expect("the folder");
        let mut names: Vec<_> = entries.map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

fn on(_: sw_export::Progress) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// Compares `given` with the golden file `name`.
fn golden(name: &str, given: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/golden").join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, given).expect("the golden file written");
    }
    assert_eq!(given, std::fs::read_to_string(&path).expect("the golden file"), "{name}");
}

#[test]
fn a_csv_says_where_it_comes_from_and_names_the_channels() {
    let bench = Bench::new(2);
    let path = bench.dir.path().join("golden.csv");
    write(bench.open(64, &[]), chosen("csv", ONE_DECIMAL), &path, &on).expect("written");
    let given = std::fs::read_to_string(path).expect("text");
    golden("spectrum.csv", &given.lines().map(without_noise).collect::<String>());
}

/// `line` with its end, each level under -150 dBFS as `noise`: what rounding leaves there differs between processors.
fn without_noise(line: &str) -> String {
    let noise = |cell: &str| cell.parse::<f64>().is_ok_and(|level| level < -150.0);
    let cells: Vec<_> = line.split(',').map(|cell| if noise(cell) { "noise" } else { cell }).collect();
    cells.join(",") + "\n"
}

#[test]
fn a_csv_reads_back_as_the_engine_gave_it() {
    let bench = Bench::new(2);
    let given = std::fs::read_to_string(bench.written("csv")).expect("text");
    let rows = given.lines().filter(|line| !line.starts_with('#')).skip(1);
    let read: Vec<Vec<f64>> = rows.map(|line| line.split(',').map(|cell| cell.parse().expect("a number")).collect()).collect();
    assert_eq!(read, bench.engine(256));
}

#[test]
fn a_workbook_reads_back_as_the_engine_gave_it_with_its_parameters_on_a_sheet_of_their_own() {
    let bench = Bench::new(2);
    let mut book: Xlsx<_> = calamine::open_workbook(bench.written("xlsx")).expect("a workbook");
    let names = book.sheet_names();
    assert_eq!(names.len(), 2, "{names:?}");
    let data = book.worksheet_range(&names[0]).expect("the data");
    let number = |cell: &Data| match cell {
        Data::Float(value) => *value,
        Data::Int(value) => *value as f64,
        // A workbook has no infinity: digital silence is text there, as the losses say.
        Data::String(text) if text == "-inf" => f64::NEG_INFINITY,
        other => panic!("a number, not {other:?}"),
    };
    let read: Vec<Vec<f64>> = data.rows().skip(1).map(|row| row.iter().map(number).collect()).collect();
    assert_eq!(read, bench.engine(256));
    let facts = book.worksheet_range(&names[1]).expect("the parameters");
    let fact = |name: &str| facts.rows().find(|row| row[0] == name).map(|row| row[1].clone());
    assert_eq!(fact("FFT size").as_ref().map(number), Some(256.0));
    assert_eq!(fact("Sample rate").as_ref().map(number), Some(8000.0));
    assert_eq!(fact("Window"), Some(Data::String("Hann".to_owned())));
}

#[test]
fn a_stopped_export_leaves_no_file_and_the_old_one_as_it_was() {
    let bench = Bench::new(1);
    let before = bench.files();
    let path = bench.dir.path().join("stopped.csv");
    let stop = |_: sw_export::Progress| ControlFlow::Break(());
    let ended = write(bench.open(4096, &[]), chosen("csv", ""), &path, &stop);
    assert!(matches!(ended, Err(WriteError::Export(ExportError::Stopped))), "{ended:?}");
    assert_eq!(bench.files(), before);
    std::fs::write(&path, "kept").expect("written");
    let ended = write(bench.open(4096, &[]), chosen("csv", ""), &path, &stop);
    assert!(matches!(ended, Err(WriteError::Export(ExportError::Stopped))), "{ended:?}");
    assert_eq!(std::fs::read_to_string(&path).expect("text"), "kept");
}

#[test]
fn a_file_that_is_not_named_stays_as_it_is() {
    let bench = Bench::new(1);
    let path = bench.dir.path().join("kept.csv");
    std::fs::write(&path, "kept").expect("written");
    let prepared = ready(bench.open(64, &[]), chosen("csv", ""), &path).expect("the format takes it");
    let ended = prepared.write(&[], &on);
    assert!(matches!(&ended, Err(WriteError::Export(ExportError::Exists(there))) if *there == path), "{ended:?}");
    assert_eq!(std::fs::read_to_string(&path).expect("text"), "kept");
}

#[test]
fn a_folder_that_is_not_there_is_told_with_its_path() {
    let bench = Bench::new(1);
    let path = bench.dir.path().join("gone").join("spectrum.csv");
    let ended = write(bench.open(64, &[]), chosen("csv", ""), &path, &on);
    let error = ended.expect_err("no folder").to_string();
    assert!(error.contains("gone"), "{error}");
}

#[test]
fn the_channels_asked_are_written_each_once_and_rising() {
    let bench = Bench::new(2);
    let names = |channels: &[u16]| -> Vec<String> {
        let opened = bench.open(64, channels);
        let ShapeOwned::Table { columns, .. } = &opened.source().track().shape else {
            panic!("a spectrum is a table")
        };
        columns.iter().map(|column| column.name.clone()).collect()
    };
    assert_eq!(names(&[]), ["Frequency", "Left", "Right"]);
    assert_eq!(names(&[1]), ["Frequency", "Right"]);
    assert_eq!(names(&[1, 0, 1]), ["Frequency", "Left", "Right"]);
}

#[test]
fn what_cannot_be_computed_is_refused_with_the_reason() {
    let bench = Bench::new(2);
    let why = |asked| match bench.try_open(asked) {
        Err(OpenError::Refused(why)) => why,
        Err(other) => panic!("refused, not {other}"),
        Ok(_) => panic!("refused, not opened"),
    };
    assert_eq!(why(bench.asked(100, &[])), ExportRefused::Fft { min: FFT_MIN, max: FFT_MAX });
    assert_eq!(why(bench.asked(64, &[2])), ExportRefused::NoChannel { channel: Index::new(2) });
    let at = |ns: i64| SessionTime::new(Nanos::new(START.0 + ns));
    let short = TimeRange::new(at(0), at(500_000)).expect("in order");
    assert!(matches!(
        why(SpectrumExportOwned { span: Some(short), ..bench.asked(64, &[]) }),
        ExportRefused::TooShort { .. }
    ));
}

#[test]
fn a_preview_shows_the_first_rows_as_the_file_has_them() {
    let bench = Bench::new(2);
    let shown = bench.preview(&chosen("csv", ONE_DECIMAL));
    assert_eq!((shown.columns_total.get(), shown.rows_total.map(Count::get)), (3, Some(33)));
    let path = bench.dir.path().join("whole.csv");
    write(bench.open(64, &[]), chosen("csv", ONE_DECIMAL), &path, &on).expect("written");
    let file = std::fs::read_to_string(path).expect("text");
    let lines: Vec<&str> = file.lines().filter(|line| !line.starts_with('#')).collect();
    let row = |at: usize| {
        shown.rows[at]
            .cells
            .iter()
            .map(|cell| cell.as_ref().map_or("", |cell| cell.as_str()))
            .collect::<Vec<_>>()
    };
    assert_eq!(row(0).join(","), lines[1]);
    assert_eq!(row(11).join(","), lines[12]);
    assert!(
        shown.says_losses.iter().any(|loss| loss.contains("round")),
        "rounded, and told: {:?}",
        shown.says_losses
    );
}

#[test]
fn the_clipboards_text_is_cells_a_spreadsheet_pastes() {
    let bench = Bench::new(1);
    let given = text(bench.open(64, &[]), &clipboard()).expect("text");
    let mut lines = given.lines();
    assert_eq!(lines.next().map(|line| line.split('\t').count()), Some(2), "the names first, no comment");
    assert_eq!(lines.count(), 33);
}

/// A table without an end.
struct Endless(TrackOwned);

impl Source for Endless {
    fn track(&self) -> &TrackOwned {
        &self.0
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let ShapeOwned::Table { columns, .. } = &self.0.shape else {
            return Ok(None);
        };
        let mut rows = Rows::new(columns);
        for _ in 0..1024 {
            rows.push(&[Cell::Int(1_000_000)])?;
        }
        Ok(rows.take())
    }
}

#[test]
fn a_text_past_the_clipboards_limit_is_refused() {
    // of a track that is there, all but its shape
    let bench = Bench::new(1);
    let column = ColumnOwned {
        name: "Count".to_owned(),
        unit: String::new(),
        description: String::new(),
        role: Role::Value,
        kind: Kind::Int { min: 0, max: 1_000_000 },
    };
    let shape = ShapeOwned::Table { columns: vec![column], rows: None };
    let track = TrackOwned { shape, ..bench.open(64, &[]).source().track().clone() };
    let max = Bytes::new(u32::try_from(EXPORT_TEXT_MAX).expect("4 MiB"));
    let ended = text(Opened::of("Endless".to_owned(), Box::new(Endless(track))), &clipboard());
    let Err(WriteError::Open(OpenError::Refused(why))) = ended else {
        panic!("refused, not {ended:?}")
    };
    assert_eq!(why, ExportRefused::TextTooLong { max });
}

#[test]
fn a_contradiction_of_the_settings_is_told_in_the_preview_with_its_field() {
    let bench = Bench::new(1);
    let comma = chosen("csv", r#"{"eventfull.text": {"decimal_sign": "Comma"}}"#);
    let shown = bench.preview(&comma);
    let refused = shown.says_refused.as_ref().expect("a separator that is the decimal sign too");
    assert!(!refused.group.is_empty() && !refused.field.is_empty(), "{refused:?}");
    let path = bench.dir.path().join("refused.csv");
    let ended = write(bench.open(64, &[]), comma, &path, &on);
    assert!(matches!(ended, Err(WriteError::Export(ExportError::Module(_)))), "{ended:?}");
    assert!(!path.exists());
}
