//! What the readers make of a file, as a session is given it.

use eventfull_feed::SampleValues;
use eventfull_reader_module::Module;
use eventfull_reader_module::tables::JobErrorOwned;
use eventfull_table_host::{FeedLink, RunError};
use eventfull_table_testkit::{RecordedTrack, Whole, read_whole};
use sw_items::logic::{LOGIC_MARK_LABEL, LogicMarkOwned, LogicWhatOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_tape::{ItemsOwned, TrackKindOwned};

/// A module with the two readers alone.
pub fn module() -> Module {
    sw_captures::add(Module::new("test.captures", "Captures", "1.0.0", "MIT"))
}

/// What `reader` makes of the file `name` with these `bytes`.
pub fn read(reader: &str, name: &str, bytes: &[u8]) -> Result<Whole, RunError> {
    let module = module();
    let readers = module.readers().readers;
    let info = readers.iter().find(|info| info.id == reader).expect("the module has the reader");
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    read_whole(&module, &link, info, name, bytes, vec![])
}

/// Why `reader` refuses the file `name` with these `bytes`.
pub fn refused(reader: &str, name: &str, bytes: &[u8]) -> String {
    match read(reader, name, bytes) {
        Ok(whole) => panic!("{name} is read: {:?}", whole.found),
        Err(RunError::Module(error)) => why(&error),
        Err(error) => panic!("{name} ends otherwise: {error:?}"),
    }
}

fn why(error: &JobErrorOwned) -> String {
    format!("{error:?}")
}

/// The labels of the tracks of `whole`, in the order of their numbers.
pub fn labels(whole: &Whole) -> Vec<String> {
    let recorded = whole.recordings.get(&0).expect("the recording");
    recorded
        .tracks
        .values()
        .map(|track| track.definition.as_ref().expect("it is defined").label.clone())
        .collect()
}

/// The track `label` of `whole`.
pub fn track(whole: &Whole, label: &str) -> RecordedTrack {
    let recorded = whole.recordings.get(&0).expect("the recording");
    let found = recorded
        .tracks
        .values()
        .find(|track| track.definition.as_ref().is_some_and(|def| def.label == label));
    found.unwrap_or_else(|| panic!("no track {label}, only {:?}", labels(whole))).clone()
}

/// The nanoseconds from one sample of the track `label` to the next, as a ratio.
pub fn period(whole: &Whole, label: &str) -> (u64, u64) {
    match track(whole, label).definition.expect("it is defined").kind {
        TrackKindOwned::Series(grid) => grid.period.parts(),
        other => panic!("{label} is no series: {other:?}"),
    }
}

/// The name of the unit of the track `label`.
pub fn unit(whole: &Whole, label: &str) -> Option<String> {
    match track(whole, label).definition.expect("it is defined").items {
        ItemsOwned::Numbers { unit, .. } => unit.map(|unit| unit.path),
        other => panic!("{label} has no numbers: {other:?}"),
    }
}

/// The levels of the lane `label`, as a letter for each channel of a sample, by the time of each stretch.
pub fn levels(whole: &Whole, label: &str, channels: usize) -> Vec<(i64, String)> {
    let stretches = track(whole, label).samples;
    let told = stretches.iter().map(|stretch| {
        let SampleValues::Bool(levels) = &stretch.values else {
            panic!("{label} has other samples")
        };
        let samples = levels
            .chunks(channels)
            .map(|sample| sample.iter().map(|level| if *level { '1' } else { '0' }).collect());
        (stretch.at.0, samples.collect::<Vec<String>>().join(" "))
    });
    told.collect()
}

/// The volts of the curve `label`, by the time of each stretch.
pub fn volts(whole: &Whole, label: &str) -> Vec<(i64, Vec<f32>)> {
    let stretches = track(whole, label).samples;
    let told = stretches.iter().map(|stretch| {
        let SampleValues::F32(volts) = &stretch.values else {
            panic!("{label} has other samples")
        };
        (stretch.at.0, volts.clone())
    });
    told.collect()
}

/// The channels that the one mark of `whole` names, and the nanoseconds it covers.
pub fn names(whole: &Whole) -> (Vec<(u8, String)>, (i64, i64)) {
    let marks = track(whole, LOGIC_MARK_LABEL).items;
    let [mark] = marks.as_slice() else {
        panic!("{} marks", marks.len())
    };
    let mark = LogicMarkOwned::from_ww_bytes_owned(&mark.payload).expect("a mark");
    let LogicWhatOwned::Taken(take) = mark.what else {
        panic!("the mark of something else")
    };
    let names = take.lines.iter().map(|line| (line.channel.get(), line.name.to_string())).collect();
    (names, (mark.start.get(), mark.end.get()))
}

/// What the file has that is not read, in sentences.
pub fn left_out(whole: &Whole) -> Vec<&str> {
    let left = whole.found.left_out.iter().chain(&whole.rest.left_out);
    left.map(|left| left.text.as_str()).collect()
}

/// What is to be known of the file, in sentences.
pub fn notes(whole: &Whole) -> Vec<&str> {
    whole.found.notes.iter().chain(&whole.rest.notes).map(|note| note.text.as_str()).collect()
}
