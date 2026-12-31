//! What the reader makes of a file, as a session is given it.

use eventfull_reader_module::Module;
use eventfull_reader_module::api::StartOwned;
use eventfull_table_host::{FeedLink, RunError};
use eventfull_table_testkit::{RecordedTrack, Whole, read_whole};
use std::collections::BTreeMap;
use sw_can_items::{SignalNumber, SignalQuantityOwned, SignalStateOwned};
use sw_items::script::{FieldValueOwned, ScriptItemOwned};
use sw_mcap::MCAP;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::RxFrameOwned;

/// A module with the reader alone.
fn module() -> Module {
    sw_mcap::add(Module::new("test.mcap", "MCAP", "1.0.0", "MIT"))
}

/// What the reader makes of the file `run.mcap` with these `bytes`.
pub fn read(bytes: &[u8]) -> Result<Whole, RunError> {
    let module = module();
    let readers = module.readers().readers;
    let info = readers.iter().find(|info| info.id == MCAP).expect("the module has the reader");
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    read_whole(&module, &link, info, "run.mcap", bytes, vec![])
}

/// The tracks of `whole` by their label; a bus by its name.
pub fn tracks(whole: &Whole) -> BTreeMap<String, RecordedTrack> {
    let recorded = whole.recordings.get(&0).expect("the recording");
    let told = recorded.tracks.values().map(|track| {
        let def = track.definition.as_ref().expect("it is defined");
        let bus = def.dimensions.iter().find(|dimension| dimension.name == sw_can::BUS_DIMENSION);
        (bus.map_or_else(|| def.label.clone(), |bus| bus.value.clone()), track.clone())
    });
    told.collect()
}

/// The labels of the tracks of `whole`, sorted.
pub fn labels(whole: &Whole) -> Vec<String> {
    tracks(whole).into_keys().collect()
}

/// When the recording starts, in nanoseconds since 1970.
pub fn starts_at(whole: &Whole) -> Option<i64> {
    match whole.found.recordings.first()?.start.as_ref()? {
        StartOwned::Utc { at, .. } => Some(at.0),
        _ => None,
    }
}

/// What the file has that is not read, in sentences.
pub fn left_out(whole: &Whole) -> Vec<&str> {
    whole.rest.left_out.iter().map(|left| left.text.as_str()).collect()
}

/// What each item of the track `label` says, `read` from its bytes, with its start.
fn told<T>(whole: &Whole, label: &str, read: impl Fn(&[u8]) -> T) -> Vec<(i64, T)> {
    let tracks = tracks(whole);
    let track = tracks.get(label).unwrap_or_else(|| panic!("no track {label}, only {:?}", labels(whole)));
    track.items.iter().map(|item| (item.start.0, read(&item.payload))).collect()
}

pub fn numbers(whole: &Whole, label: &str) -> Vec<(i64, f64)> {
    told(whole, label, |bytes| SignalNumber::from_ww_bytes_owned(bytes).expect("a number").value)
}

/// The numbers of a track with their unit, as text.
pub fn quantities(whole: &Whole, label: &str) -> Vec<(i64, String)> {
    told(whole, label, |bytes| {
        SignalQuantityOwned::from_ww_bytes_owned(bytes).expect("a quantity").value.to_string()
    })
}

pub fn states(whole: &Whole, label: &str) -> Vec<(i64, String)> {
    told(whole, label, |bytes| {
        let state = SignalStateOwned::from_ww_bytes_owned(bytes).expect("a state");
        state.label.map_or_else(String::new, |label| label.as_str().to_owned())
    })
}

pub fn frames(whole: &Whole, bus: &str) -> Vec<(i64, RxFrameOwned)> {
    told(whole, bus, |bytes| RxFrameOwned::from_ww_bytes_owned(bytes).expect("a frame"))
}

/// The lines of a log: the title, and each value as `name=text`.
pub fn lines(whole: &Whole, label: &str) -> Vec<(i64, String)> {
    told(whole, label, |bytes| {
        let line = ScriptItemOwned::from_ww_bytes_owned(bytes).expect("a line");
        let mut text = line.title.as_str().to_owned();
        for field in line.values.iter() {
            let value = match &field.value {
                FieldValueOwned::Text(text) => text.as_str().to_owned(),
                FieldValueOwned::Integer { value, .. } => value.to_string(),
                other => format!("{other:?}"),
            };
            text.push_str(&format!(" {}={value}", field.name.as_str()));
        }
        text
    })
}
