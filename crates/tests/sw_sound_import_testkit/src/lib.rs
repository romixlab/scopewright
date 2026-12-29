//! Sound files on a track of a store, taken in as the app takes them (FILE-2): the app's own reader reads them, by the importer a test gives, and
//! their samples go on a run with a clock of its own, set where the file starts.

use core::ops::ControlFlow;
use std::error::Error;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;
use sw_capture::{Captures, RunId, Tick, TickSpan, TrackId, record};
use sw_data::import::{FileBytes, Importer, Looked, ReadAs, ReaderId, Recorded};
use sw_modules::InUse;
use sw_sound::{FoundSound, NewRun, SoundImport};
use ww_si::units::Sample;
use ww_si::{Bytes, Count};

/// Why a file is not taken in.
pub type Refused = Box<dyn Error + Send + Sync>;

/// A sound that was taken in.
#[derive(Debug, Clone)]
pub struct Taken {
    /// The file's run.
    pub run: RunId,
    /// The track that holds its samples.
    pub track: TrackId,
    /// Where they stand on the session's clock: from the first to just after the last.
    pub span: TickSpan,
    /// What the reader found.
    pub found: FoundSound,
    /// What of the file is missing, in the few words of a job's phase; `None` for a whole one.
    pub missing: Option<String>,
}

/// A file on the disk of a test, which nothing else changes.
struct OnDisk {
    name: String,
    file: File,
    size: Bytes<u64>,
}

impl OnDisk {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let size = Bytes::new(file.metadata()?.len());
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Ok(Self { name, file, size })
    }
}

impl FileBytes for OnDisk {
    fn name(&self) -> &str {
        &self.name
    }

    fn size(&self) -> Bytes<u64> {
        self.size
    }

    fn mark(&self) -> String {
        String::new()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        self.file.seek(SeekFrom::Start(at.get()))?;
        let mut bytes = Vec::new();
        (&mut self.file).take(len.get().into()).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn unchanged(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn read_as() -> ReadAs {
    ReadAs {
        reader: ReaderId {
            module: sw_readers::MODULE.to_owned(),
            reader: sw_readers::SOUND.to_owned(),
        },
        settings: Vec::new(),
    }
}

fn looked(importer: &Importer, file: &mut OnDisk) -> Result<(Looked, FoundSound), Refused> {
    let looked = importer.look(&InUse::own().readers, file, &read_as())?;
    let sound = FoundSound::of(&looked.found)?;
    Ok((looked, sound))
}

/// What the app's reader, run by `importer`, finds in the sound file at `path`.
///
/// # Errors
///
/// The file does not open, or the reader does not take it.
pub fn look(importer: &Importer, path: &Path) -> Result<FoundSound, Refused> {
    Ok(looked(importer, &mut OnDisk::open(path)?)?.1)
}

/// Takes the sound file at `path` in by `importer` on a run of `captures` told by `nonce`, its first sample at `at`, and shows it on the
/// track named after `name`.
///
/// # Errors
///
/// As [`look`], or its samples do not come or are not stored: nothing of it is there then.
pub fn take_in(importer: &Importer, captures: &Captures, nonce: u64, path: &Path, (name, at): (&str, Tick)) -> Result<Taken, Refused> {
    take_in_while(importer, captures, nonce, path, (name, at), &|_| ControlFlow::Continue(()))
}

/// [`take_in`] while `go`, told the samples written so far, does not break.
///
/// # Errors
///
/// As [`take_in`], and when `go` broke.
pub fn take_in_while(
    importer: &Importer,
    captures: &Captures,
    nonce: u64,
    path: &Path,
    (name, at): (&str, Tick),
    go: &(dyn Fn(Count<Sample, u64>) -> ControlFlow<()> + Sync),
) -> Result<Taken, Refused> {
    let mut file = OnDisk::open(path)?;
    let (looked, found) = looked(importer, &mut file)?;
    let clock = captures.file_clock(nonce);
    let mut sound = SoundImport::new(captures.store().clone(), &format!("test.{nonce}"), || None);
    let new = NewRun {
        record: record(found.about().cloned()),
        options: captures.run_options(nonce),
        clock: Captures::clock_of_file(clock)?,
        name: name.to_owned(),
        stored: found.stored(),
    };
    sound.expect(found.clone(), new);
    let progress = sound.progress();
    let go = |_| go(progress());
    let recorded = Recorded { read_as: &read_as(), looked: &looked };
    let rest = importer.read_recordings(&InUse::own().readers, &mut file, recorded, &mut sound, &go)?;
    let written = *sound.written().first().ok_or("the reader gave no recording")?;
    captures.place_file(clock, at)?;
    captures.show(written.run)?;
    let on_session = |tick: Tick| Tick(at.0 + tick.0);
    let span = TickSpan::new(on_session(written.span.start()), on_session(written.span.end())).ok_or("the sound is too late")?;
    let left: Vec<&str> = looked.found.left_out.iter().chain(&rest.left_out).map(|left| left.text.as_str()).collect();
    let missing = sw_sound_files::in_few_words(&left);
    Ok(Taken { run: written.run, track: written.track, span, found, missing })
}
