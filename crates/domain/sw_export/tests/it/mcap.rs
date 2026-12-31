//! Tracks of a session as MCAP files (FILE-27), read back by the reader of the container alone.

use crate::frames::{frames, two_buses};
use crate::{chosen, on, origin, write};
use sw_describe::Describers;
use sw_export::{Modules, offers, open};
use sw_exports_api::ExportKind;
use sw_mcap::container::Reader;
use ww_si::Bytes;

/// The messages of `file`: the topic and the time of each.
fn messages(file: &[u8]) -> Vec<(String, u64)> {
    let mut reader = Reader::new(Bytes::new(file.len() as u64));
    let mut messages = Vec::new();
    while let Some(part) = reader.lacks() {
        let bytes = file.get(part.start as usize..part.end as usize).expect("within the file");
        let batch = reader.feed(bytes.to_vec());
        for message in batch.messages() {
            let channel = reader.channels().get(&message.channel).expect("a channel of the file");
            messages.push((channel.topic.clone(), message.at.get()));
        }
    }
    assert_eq!(reader.faults(), []);
    messages
}

#[test]
fn the_buses_of_a_session_are_channels_on_one_clock() {
    let (captures, tracks) = two_buses();
    let folder = tempfile::tempdir().expect("a scratch folder");
    let path = folder.path().join("buses.mcap");
    let opened = open(&captures, &frames(&tracks, None), &origin(), &Describers::default()).expect("opens");
    write(opened, chosen("mcap", ""), &path, &on).expect("written");
    let messages = messages(&std::fs::read(&path).expect("the file"));
    let told: Vec<_> = messages.iter().map(|(topic, at)| (topic.as_str(), *at)).collect();
    assert_eq!(told, [("can0", 1_000_000), ("can1", 2_000_000), ("can0", 3_000_000), ("can1", 4_000_000)]);
}

#[test]
fn frames_go_into_an_mcap_file_and_a_spectrum_says_why_not() {
    let (captures, [track, _]) = two_buses();
    let listed = offers(&Modules::built_in().expect("built in"), &captures, track.track);
    let id = format!("{}/mcap", sw_export::BUILT_IN);
    let off = |kind| {
        let offer = listed.iter().find(|offer| offer.kind == kind && offer.format.as_str() == id);
        offer.unwrap_or_else(|| panic!("{kind:?} among {listed:?}")).off.is_some()
    };
    assert!(!off(ExportKind::Frames));
    assert!(off(ExportKind::Spectrum), "it is no series");
}
