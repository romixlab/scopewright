//! Sound files read onto a series track of a tape, and such a track read back as sound to
//! play (FILE-2).
//!
//! A track stores the samples as their file does ([Stored]): 8 and 16-bit integers as `i16`, 24 and 32-bit as `i32`, floats
//! as `f32`, or as the wider type of a track the file joins (FILE-4, FILE-10), its scale making each full scale 1. The
//! session's store then holds the sound: producers such as a spectrogram run on the track, and a saved project keeps it
//! without the file.
//!
//! [SoundImport] takes in what a reader of files gives (DATA-15): its samples on a run that nothing shows yet, on the clock
//! and as the type the session wants, and the copies of the runs a wider file widens. [FoundSound] is what such a reader
//! found.
//!
//! [modified] gives the time a file was last modified, and [MadeSource] says what a time a file was made comes from (FILE-4).
//!
//! [source] gives what a sound file says of itself, its format and tags, which [source_item] keeps as the application
//! item of the record of the run the file is read onto and [source_of] reads back; [source_text] is what a sound
//! track's lane shows of it (FILE-6). [card_source] gives the same item for a sound card's take (DEV-19).
//!
//! [EventDescriber] tells what happened to a sound card's stream while it was recorded (TL-299).
//!
//! [TrackSound] reads such a track back as a [SoundRead] at its own rate and channels. [LaneSound] reads every run on one
//! track as one, silence between them, at any shape: the player takes it at the sound device's (FILE-7). The tracks of a
//! recording whose channels went onto a track each play together, each on its own side, and a [Mix] leaves some out
//! (FILE-19). The sound of a take that still records grows with it: [Reach] says how far (TL-376).
//!
//! [TimelineMix] plays every lane of a timeline together: added up, turned down softly where the sum goes past full
//! scale, each lane read on a thread of its own. A [Choice] says which tracks are muted and soloed (FILE-19).
//!
//! [Spectrogram] computes the spectrogram of such a track in batches, its result a run of the same store shown as it
//! grows (TL-10). [spectrum()] computes the spectrum of a span of such a track with the same engine, and [Tones] finds what
//! stands out of it: tones, harmonics and the noise floor (TL-291).

mod card;
mod choice;
mod error;
mod event;
mod grid;
mod import;
mod lane;
mod limiter;
mod lock;
mod made;
mod mix;
mod reach;
mod shelf;
mod spectrogram;
mod spectrum;
mod timeline;
mod tones;
mod track;
mod widen;
mod write;

pub use card::{TakeName, card_of, card_source};
pub use choice::{Choice, Silent};
pub use error::SoundError;
pub use event::{EVENT_CHANGE, EVENT_LOSS, EVENT_NOTE, EventDescriber};
pub use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream};
pub use eventfull_spectrogram::{
    EngineKind, Error as SpectrogramError, PRODUCER as SPECTROGRAM_PRODUCER, Settings as SpectrogramSettings, ThreadSource,
    Threads as SpectrogramThreads, ThreadsError as SpectrogramThreadsError, WindowKind,
};
pub use eventfull_symphonia::Reshape;
pub use import::{FoundSound, Halted, ImportFault, NewRun, SoundImport, Written, may_write};
pub use made::{MadeSource, modified};
pub use mix::{LaneSound, LaneStream, Mix};
pub use reach::{Reach, Reached};
pub use shelf::{Patience, Trouble, Wait, endless_patience, patience_of_play};
pub use spectrogram::{Read, Spectrogram, is_spectrogram};
pub use spectrum::{
    FFT_MIN, SPECTRUM_CHANNELS_MAX, SPECTRUM_SAMPLES_MAX, Spectrum, SpectrumSettings, channel_name, channel_names, level, newest, spectrum,
};
pub use sw_sound_files::Encoding;
pub use sw_sound_files::source::{SourceText, facts_text, source, source_item, source_of, source_of_item, source_text};
pub use timeline::{Spawn, TimelineMix, TimelineSound, TimelineStream};
pub use tones::{Figures, Frequency, HARMONIC_MAX, Power, TONES_MAX, Tone, ToneIs, Tones};
pub use track::{TrackSound, TrackStream, sound_track, sound_tracks, sounding_tracks};
pub use write::{FILE, LABEL, SAMPLES_MAX, Stored, is_sound};
