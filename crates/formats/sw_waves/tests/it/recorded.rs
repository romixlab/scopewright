//! What the reader makes of a file, as a session is given it.

use eventfull_reader_module::module_api::GroupValueOwned;
use eventfull_reader_module::{Module, value};
use eventfull_table_host::{FeedLink, RunError};
use eventfull_table_testkit::{RecordedTrack, Whole, read_whole};
use sw_can_items::SignalNumber;
use sw_items::wave::{WaveFineNumber, WaveLevelsOwned, WaveScopesOwned, WaveTextOwned, WaveTime};
use sw_waves::{Levels, VCD, WaveSettingsOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::Index;
use ww_tape::TrackKindOwned;
use ww_tape::bank::{LevelsDefOwned, SignalNameOwned};

/// The start and the end of an item in femtoseconds. The end is that of its nanosecond.
pub type Span = (i64, i64);

/// A module with the readers alone.
pub fn module() -> Module {
    sw_waves::add(Module::new("test.waves", "Waveforms", "1.0.0", "MIT"))
}

/// What the reader of VCD makes of a file with these `bytes`, of which `scopes` are picked.
pub fn read(bytes: &[u8], scopes: &[&str]) -> Result<Whole, RunError> {
    read_as(VCD, bytes, scopes)
}

/// What the reader with the id `format` makes of the file `run` of its format with these `bytes`, of which `scopes` are picked.
pub fn read_as(format: &str, bytes: &[u8], scopes: &[&str]) -> Result<Whole, RunError> {
    let module = module();
    let readers = module.readers().readers;
    let info = readers.iter().find(|info| info.id == format).expect("the module has the reader");
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    read_whole(&module, &link, info, &format!("run.{format}"), bytes, picked(scopes))
}

/// The settings that pick `scopes`.
fn picked(scopes: &[&str]) -> Vec<GroupValueOwned> {
    let settings = WaveSettingsOwned { scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect() };
    vec![value(&settings).expect("they encode")]
}

/// The labels of the tracks of `whole`, in the order of the file.
pub fn labels(whole: &Whole) -> Vec<String> {
    let recorded = whole.recordings.get(&0).expect("the recording");
    recorded
        .tracks
        .values()
        .map(|track| track.definition.as_ref().expect("it is defined").label.clone())
        .collect()
}

/// The scopes that the reader lists: the path and the signals of each.
pub fn scopes(whole: &Whole) -> (Vec<(String, u64)>, WaveScopesOwned) {
    let about = whole.found.recordings.first().and_then(|recording| recording.about.as_ref()).expect("the scopes");
    let scopes = WaveScopesOwned::from_ww_bytes_owned(&about.value).expect("a list of scopes");
    let rows = scopes.scopes.iter().map(|scope| (scope.path.to_string(), scope.signals.get())).collect();
    (rows, scopes)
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

/// The track `label` of `whole`.
fn track(whole: &Whole, label: &str) -> RecordedTrack {
    let recorded = whole.recordings.get(&0).expect("the recording");
    let found = recorded
        .tracks
        .values()
        .find(|track| track.definition.as_ref().is_some_and(|def| def.label == label));
    found.unwrap_or_else(|| panic!("no track {label}, only {:?}", labels(whole))).clone()
}

fn femtos(nanos: i64, beyond: WaveTime) -> i64 {
    let beyond = match beyond {
        WaveTime::After(femtos) => i64::from(femtos.get()),
        _ => 0,
    };
    nanos * 1_000_000 + beyond
}

/// The levels of the signal `label` as letters, each with its time in femtoseconds.
pub fn levels(whole: &Whole, label: &str) -> Vec<(Span, String)> {
    let items = track(whole, label).items;
    let told = items.iter().map(|item| {
        let levels = WaveLevelsOwned::from_ww_bytes_owned(&item.payload).expect("levels");
        ((femtos(item.start.0, levels.time), femtos(item.end.0, WaveTime::Whole)), letters(&levels))
    });
    told.collect()
}

/// The levels of the signal `label` as letters, each with the nanosecond it starts at: for times that femtoseconds cannot hold.
pub fn starts(whole: &Whole, label: &str) -> Vec<(i64, String)> {
    let items = track(whole, label).items;
    let told = items.iter().map(|item| {
        let levels = WaveLevelsOwned::from_ww_bytes_owned(&item.payload).expect("levels");
        (item.start.0, letters(&levels))
    });
    told.collect()
}

/// The track of `whole` that is a bank, and its definition.
fn banked(whole: &Whole) -> (&RecordedTrack, &LevelsDefOwned) {
    let recorded = whole.recordings.get(&0).expect("the recording");
    let banks = recorded.tracks.values().filter_map(|track| match &track.definition.as_ref()?.kind {
        TrackKindOwned::Levels(bank) => Some((track, bank)),
        _ => None,
    });
    banks.last().expect("a bank")
}

/// The definition of the bank of `whole`.
pub fn bank(whole: &Whole) -> &LevelsDefOwned {
    banked(whole).1
}

/// A name in `bank` with its scopes before it.
fn path(bank: &LevelsDefOwned, name: &SignalNameOwned) -> String {
    let mut path = name.name.clone();
    let mut scope = name.scope.0;
    while scope > 0 {
        let around = &bank.scopes[scope as usize - 1];
        path = format!("{}.{path}", around.name);
        scope = around.parent.0;
    }
    path
}

/// Each name in the bank of `whole` with the number of its signal.
pub fn names(whole: &Whole) -> Vec<(String, u32)> {
    let bank = bank(whole);
    bank.names.iter().map(|name| (path(bank, name), name.signal.0)).collect()
}

/// What the signal called `name` in the bank of `whole` is from when on, in nanoseconds, as letters with the highest bit
/// first.
pub fn steps(whole: &Whole, name: &str) -> Vec<(i64, String)> {
    let (track, bank) = banked(whole);
    let (_, signal) = names(whole)
        .into_iter()
        .find(|(path, _)| path == name)
        .unwrap_or_else(|| panic!("no signal {name}"));
    let width = bank.signals[signal as usize].width.0;
    let steps = track.bank.signals.get(&signal).into_iter().flatten();
    let told = steps.map(|(at, level)| {
        let level = level.as_ref().expect("a signal of a file stays known");
        let letter = |wire| level.levels().level(Index::new(wire)).expect("a level").letter();
        (at.0, (0..width).rev().map(letter).collect())
    });
    told.collect()
}

/// The `levels` of an item as letters.
fn letters(levels: &WaveLevelsOwned) -> String {
    let planes = [&levels.value, &levels.other, &levels.weak, &levels.special];
    Levels::of_planes(levels.width, planes.map(|plane| plane.as_slice())).letters()
}

/// From when to when the bank of `whole` is known, in nanoseconds.
pub fn known(whole: &Whole) -> Vec<(i64, i64)> {
    let (track, _) = banked(whole);
    track.bank.known.iter().map(|(from, to)| (from.0, to.0)).collect()
}

/// The numbers of the signal `label` of a file with steps below a nanosecond, each with its time in femtoseconds.
pub fn fine_numbers(whole: &Whole, label: &str) -> Vec<(i64, f64)> {
    let items = track(whole, label).items;
    let told = items.iter().map(|item| {
        let number = WaveFineNumber::from_ww_bytes_owned(&item.payload).expect("a number");
        (femtos(item.start.0, number.time), number.value)
    });
    told.collect()
}

/// The numbers of the signal `label`, each with its time in nanoseconds.
pub fn numbers(whole: &Whole, label: &str) -> Vec<(i64, f64)> {
    let items = track(whole, label).items;
    items
        .iter()
        .map(|item| (item.start.0, SignalNumber::from_ww_bytes_owned(&item.payload).expect("a number").value))
        .collect()
}

/// The texts of the signal `label`, none for an event, each with its time in femtoseconds.
pub fn texts(whole: &Whole, label: &str) -> Vec<(i64, Option<String>)> {
    let items = track(whole, label).items;
    let told = items.iter().map(|item| {
        let text = WaveTextOwned::from_ww_bytes_owned(&item.payload).expect("a text");
        (femtos(item.start.0, text.time), text.text.map(|text| text.into_inner()))
    });
    told.collect()
}
