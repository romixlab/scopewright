//! The spectrum of a span of a series as a table: a row per frequency, a column per channel.

use crate::about::{self, fact, text};
use crate::{OpenError, Opened, Origin};
use eventfull_export_host::api::{ColumnOwned, DataOwned, FactOwned, Kind, Role, ScalarOwned, ShapeOwned, TrackOwned};
use eventfull_export_host::{Cell, Rows, Source, SourceError};
use eventfull_store::Store;
use eventfull_time::{Tick, TickSpan};
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_exports_api::{ExportRefused, SpectrumExportOwned};
use sw_session_api::{FFT_MAX, FFT_MIN, SpectrumWindow};
use sw_sound::{SoundError, Spectrum, SpectrumSettings, WindowKind};

/// All of the session's time. Half of the clock's range each way, so a shift between two clocks stays in it.
const EVERYTHING: (Tick, Tick) = (Tick(i64::MIN / 2), Tick(i64::MAX / 2));
/// The unit of a level.
pub(crate) const DBFS: &str = "dBFS";
/// What the averaging is called in the file.
const AVERAGING: &str = "mean power of frames that overlap by half (Welch)";

/// A computed spectrum, given a row per bin.
pub(crate) struct SpectrumTable {
    track: TrackOwned,
    rows: Rows,
    spectrum: Spectrum,
    /// The channels written, rising.
    channels: Vec<usize>,
    /// The next bin to give.
    next: usize,
}

/// Whether `asked` can be computed, as far as that is known without reading the samples; the first run that holds the
/// series.
pub(crate) fn check(store: &Store, asked: &SpectrumExportOwned) -> Result<RunId, OpenError> {
    if !asked.fft.get().is_power_of_two() || !(FFT_MIN..=FFT_MAX).contains(&asked.fft) {
        return Err(OpenError::Refused(ExportRefused::Fft { min: FFT_MIN, max: FFT_MAX }));
    }
    if matches!(asked.window, SpectrumWindow::Unknown(_)) {
        return Err(OpenError::Refused(ExportRefused::UnknownKind));
    }
    let held = sw_jobs::series::series_of(store, asked.track.track).ok_or(OpenError::NotSeries)?;
    Ok(held.run)
}

/// Computes the spectrum `asked` names in `captures`, which comes from `origin`.
pub(crate) fn open(captures: &Captures, asked: &SpectrumExportOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let store = captures.store();
    let track = asked.track.track;
    let run = check(store, asked)?;
    let everything = TickSpan::new(EVERYTHING.0, EVERYTHING.1).expect("in order");
    let span = about::span(asked.span)?.unwrap_or(everything);
    let parts = sw_jobs::series::shown_over(captures, track, span).map_err(OpenError::Store)?;
    let settings = SpectrumSettings {
        fft: asked.fft,
        window: window_of(asked.window),
        ..SpectrumSettings::default()
    };
    let spectrum = sw_sound::spectrum(captures, track, &parts, settings).map_err(refused)?;
    let channels = about::channels(&asked.channels, spectrum.channels.len())?;
    let (label, sound) = about::named(captures, run, track);
    let columns = columns(&spectrum, &channels, sound);
    let table = SpectrumTable {
        rows: Rows::new(&columns),
        track: TrackOwned {
            name: label.clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock: about::clock(captures),
            facts: facts(&spectrum, asked.window, (&label, origin)),
            shape: ShapeOwned::Table {
                columns,
                rows: Some(spectrum.channels.first().map_or(0, Vec::len) as u64),
            },
        },
        spectrum,
        channels,
        next: 0,
    };
    Ok(Opened::of(format!("{label} spectrum"), Box::new(table)))
}

/// The columns a spectrum of the track called `label` has, without its data: a format that needs a time does not take them.
pub(crate) fn head(captures: &Captures, label: String) -> TrackOwned {
    let column = |name: &str, unit: &str| ColumnOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        description: String::new(),
        role: Role::Value,
        kind: Kind::F64,
    };
    TrackOwned {
        name: label,
        source: String::new(),
        clock: about::clock(captures),
        facts: Vec::new(),
        shape: ShapeOwned::Table {
            columns: vec![column("Frequency", "Hz"), column("Level", DBFS)],
            rows: None,
        },
    }
}

impl SpectrumTable {
    /// The row of bin `bin`: its frequency, and the level of each channel written.
    fn row(&self, bin: usize) -> Vec<Cell<'static>> {
        let powers = self.channels.iter().map(|channel| self.spectrum.channels.get(*channel)?.get(bin).copied());
        let levels = powers.map(|power| power.map_or(Cell::NotRecorded, |power| Cell::F64(sw_sound::level(power))));
        core::iter::once(frequency(&self.spectrum, bin)).chain(levels).collect()
    }
}

impl Source for SpectrumTable {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let bins = self.spectrum.channels.first().map_or(0, Vec::len);
        while self.next < bins && !self.rows.is_full() {
            let row = self.row(self.next);
            self.rows.push(&row)?;
            self.next += 1;
        }
        Ok(self.rows.take())
    }
}

/// The engine's window for `window`; Hann for one this version does not know, as the spectrogram takes it.
fn window_of(window: SpectrumWindow) -> WindowKind {
    match window {
        SpectrumWindow::Rectangular => WindowKind::Rectangular,
        SpectrumWindow::BlackmanHarris => WindowKind::BlackmanHarris,
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => WindowKind::Hann,
    }
}

/// The name of `window` in the file.
pub(crate) const fn window_name(window: SpectrumWindow) -> &'static str {
    match window {
        SpectrumWindow::Rectangular => "Rectangular",
        SpectrumWindow::BlackmanHarris => "Blackman-Harris",
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => "Hann",
    }
}

/// Why no spectrum was computed: what the caller can change is a refusal.
fn refused(error: SoundError) -> OpenError {
    match error {
        SoundError::Short { min } => OpenError::Refused(ExportRefused::TooShort { min }),
        SoundError::Rates { .. } => OpenError::Refused(ExportRefused::MixedRates),
        SoundError::Series(_) => OpenError::NotSeries,
        other => OpenError::Spectrum(other),
    }
}

/// The hertz from a bin to the next as a ratio; `None` for a rate whose parts are too large for one.
fn bin_width(spectrum: &Spectrum) -> Option<(u64, u64)> {
    let (num, den) = spectrum.rate.parts();
    Some((num, den.checked_mul(u64::from(spectrum.fft.get()))?))
}

/// The frequency of bin `bin`, exact where [bin_width] is a ratio.
fn frequency(spectrum: &Spectrum, bin: usize) -> Cell<'static> {
    match bin_width(spectrum) {
        Some((num, den)) => Cell::Ratio {
            num: (bin as i128 - spectrum.zero_bin() as i128) * i128::from(num),
            den,
        },
        None => Cell::F64(spectrum.frequency(bin)),
    }
}

/// The columns of `spectrum`: the frequency, and the level of each of `channels`, named as those of a `sound` are.
fn columns(spectrum: &Spectrum, channels: &[usize], sound: bool) -> Vec<ColumnOwned> {
    let held = spectrum.channels.len();
    let level = |channel: &usize| ColumnOwned {
        name: sw_sound::channel_name(*channel, (held, sound)),
        unit: DBFS.to_owned(),
        description: "Mean power of the bin, in decibels at full scale: a full-scale sine reads -3.01 over its bins".to_owned(),
        role: Role::Value,
        kind: Kind::F64,
    };
    let first = ColumnOwned {
        name: "Frequency".to_owned(),
        unit: "Hz".to_owned(),
        description: "The middle of the bin".to_owned(),
        role: Role::Value,
        kind: bin_width(spectrum).map_or(Kind::F64, |(_, den)| Kind::Ratio { den }),
    };
    core::iter::once(first).chain(channels.iter().map(level)).collect()
}

/// Where `spectrum` of the track called `label` comes from and what it was computed with.
fn facts(spectrum: &Spectrum, window: SpectrumWindow, (label, origin): (&str, &Origin)) -> Vec<FactOwned> {
    let with = |name: &str, value: ScalarOwned, unit: &str| FactOwned { name: name.to_owned(), value, unit: unit.to_owned() };
    let count = |name: &str, value: u64, unit: &str| with(name, ScalarOwned::Int(i128::from(value)), unit);
    let (num, den) = spectrum.rate.parts();
    let mut facts = vec![text("Project", &origin.project), text("Track", label)];
    facts.extend(origin.file.as_deref().map(|file| text("File", file)));
    facts.extend([
        fact("Span from", ScalarOwned::Time(spectrum.span.start().0)),
        fact("Span to", ScalarOwned::Time(spectrum.span.end().0)),
        with("Sample rate", ScalarOwned::Ratio { num: i128::from(num), den }, "Hz"),
        count("FFT size", u64::from(spectrum.fft.get()), "samples"),
        text("Window", window_name(window)),
        text("Averaging", AVERAGING),
        count("Frames averaged", spectrum.frames.get(), ""),
        count("Samples read", spectrum.samples.get(), "samples"),
        count("Samples in the span", spectrum.held.get(), "samples"),
        text("Scopewright", &origin.app),
    ]);
    facts
}
