//! What a sound file holds, as the app is told it: one recording with one track.

use eventfull_reader_module::BundleOwned;
use eventfull_reader_module::Result as ReadResult;
use eventfull_reader_module::api::{ABOUT_BYTES_MAX, Amount, FoundClockOwned, FoundOwned, FoundTrackOwned, LeftOutOwned, RecordingOwned};
use eventfull_reader_module::failed;
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, name};
use eventfull_time::{ClockDefOwned, ClockKey, ClockOrigin, Rate};
use shrink_wrap::prelude::{MaxLen, UNib32};
use sw_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE};
use sw_sound_files::source::{source, source_item};
use sw_sound_files::{Encoding, Ends, SoundFile};
use ww_tape::samples::Scalar;
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{
    ClockNum, DimensionOwned, Element, ElementDesc, GridDefOwned, ItemsOwned, Magnitude, MagnitudeOf, Ratio64, Segment, TrackDefOwned,
    TrackKindOwned, TrackNum, TrackRepeat, TypedItemOwned, track_key,
};

use crate::rest::damage_sentences;
use crate::start::start;

/// The track of a sound file, with all its channels.
pub const SOUND: TrackNum = TrackNum::new(1);
/// The clock of a sound file, which counts its samples.
const CLOCK: ClockNum = ClockNum::new(1);
/// The label of the track.
const LABEL: &str = "Sound";
/// The dimension of the track that names the file.
const FILE: &str = "file";
/// The root of the keys of a session's tracks, as `sw_capture` has it: the track gets the key it has in a session.
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;
/// The finest summary of the track holds 2^this samples, as in a session.
const SUMMARY_BASE_SHIFT: u8 = 6;

/// What `file`, called `file_name`, holds.
///
/// # Errors
///
/// What the file says of itself cannot be written.
pub(crate) fn found(file: &SoundFile, file_name: &str) -> ReadResult<FoundOwned> {
    let head = file.head();
    let file_name = name(file_name);
    let (about, tags_left) = about(file)?;
    let (start, undated) = start(head);
    let mut left_out = damage_sentences(file.damage());
    if tags_left > 0 {
        left_out.push(format!("{tags_left} of its tags are left out: together they are too long."));
    }
    let amount = head.samples.map(|samples| Amount::Stated(samples.get()));
    let amount = amount.or_else(|| file.samples_about().map(|samples| Amount::About(samples.get())));
    let recording = RecordingOwned {
        name: file_name.clone(),
        conditions: vec![],
        start,
        about: Some(about),
        clocks: vec![FoundClockOwned { number: CLOCK, clock: clock(head.shape.rate.get()) }],
        bundles: vec![BundleOwned { hash: SOURCE_API_HASH.to_vec(), bytes: SOURCE_BUNDLE.to_vec() }],
        tracks: vec![FoundTrackOwned { def: track(file, file_name)?, amount }],
    };
    Ok(FoundOwned {
        recordings: vec![recording],
        notes: silence(head.ends).into_iter().chain(undated).collect(),
        left_out: left_out.into_iter().map(|text| LeftOutOwned { text, at: None }).collect(),
        ..FoundOwned::default()
    })
}

/// What to know of the silence an encoder added.
fn silence(ends: Ends) -> Option<NoteOwned> {
    let text = "The file does not say how much silence its encoder added. It is still there, before the sound and after it.";
    (ends == Ends::Unknown).then(|| NoteOwned { level: NoteLevel::Told, place: Place::All, text: text.to_owned() })
}

/// What `file` says of itself, and how many of its last tags are left out so that it fits.
fn about(file: &SoundFile) -> ReadResult<(TypedItemOwned, usize)> {
    let mut source = source(file);
    let all = source.tags.len();
    loop {
        let item = source_item(&source).map_err(|e| failed(format!("What the file says of itself cannot be written: {e:?}.")))?;
        let kept = source.tags.len();
        if item.value.len() <= ABOUT_BYTES_MAX || kept == 0 {
            return Ok((item, all - kept));
        }
        let tags: Vec<_> = source.tags.iter().take(kept - 1).cloned().collect();
        source.tags = MaxLen::new(tags.into()).map_err(|e| failed(format!("The tags of the file cannot be written: {e:?}.")))?;
    }
}

/// A clock that counts the samples of a file of `rate` samples a second.
fn clock(rate: u32) -> ClockDefOwned {
    let rate = u64::from(rate);
    ClockDefOwned {
        key: ClockKey(1),
        origin: ClockOrigin::RunStart,
        rate: Rate::new(Magnitude::new(rate, 1, 0, 0, 0)),
        resolution: MagnitudeOf::new(Magnitude::new(1, rate, 0, 0, 0)),
        label: "samples".to_owned(),
    }
}

/// How the track stores a sample of a file that stores it as `encoding`, and what its number is worth: full scale is 1.
const fn stored(encoding: Encoding) -> (Scalar, Magnitude) {
    match encoding {
        Encoding::Int8 | Encoding::Int16 => (Scalar::I16, Magnitude::new(1, 1, 0, -15, 0)),
        Encoding::Int24 | Encoding::Int32 => (Scalar::I32, Magnitude::new(1, 1, 0, -31, 0)),
        Encoding::Float32 | Encoding::Float64 => (Scalar::F32, Magnitude::ONE),
    }
}

/// The track of `file`, called `file_name`: as a session has it, but on the clock of the file.
fn track(file: &SoundFile, file_name: String) -> ReadResult<TrackDefOwned> {
    let head = file.head();
    let (scalar, scale) = stored(head.encoding);
    let element = ElementDesc::of(Element::of_scalar(scalar));
    let grid = GridDefOwned {
        channels: UNib32(u32::from(head.shape.channels.get())),
        period: Ratio64::new(1, 1).ok_or_else(|| failed("A period of one tick is no ratio."))?,
        scale,
        summaries: Some(SeriesSummarySpec {
            base_shift: SUMMARY_BASE_SHIFT,
            stats: SeriesStats::all(element),
            clip: None,
        }),
        media: None,
        axes: vec![],
    };
    Ok(TrackDefOwned {
        number: SOUND,
        key: track_key(TRACK_KEY_ROOT, &[Segment::Name(LABEL), Segment::Name(&file_name)]),
        clock: CLOCK,
        dimensions: vec![DimensionOwned { name: FILE.to_owned(), value: file_name }],
        items: ItemsOwned::Numbers { element, unit: None },
        label: LABEL.to_owned(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Series(grid),
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
    })
}
