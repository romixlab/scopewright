//! What tells lanes of one name apart. A head shows the last part of a track's name alone, so two buses of two devices are
//! both `I2C`: the line under it begins with what differs, and with no more than that.

use std::collections::{BTreeMap, BTreeSet};
use sw_capture::eventfull_store::{LaneTrack, TrackFacts};
use sw_decode::{DECODER_DIMENSION, OUTPUT_DIMENSION};

use super::words::{Reader, Words};

/// The part of a track's name before its last: `uart[0]` of `uart[0].rx`.
const BEFORE: &str = "the name before its last part";
/// The name of the track that a decoder or an analysis read.
const INPUT: &str = "the input";
/// What may tell two lanes apart, a dimension's name or one of the two above: what says most to a person first.
const MARKS: [&str; 14] = [
    OUTPUT_DIMENSION,
    BEFORE,
    "device",
    "module",
    "bus",
    "analyzer",
    "file",
    "camera",
    "actor",
    INPUT,
    DECODER_DIMENSION,
    "index",
    "made",
    "kind",
];
/// The marks that name where a track comes from, for a lane that has nothing else to say.
const SOURCES: [&str; 8] = ["device", BEFORE, "file", "bus", "module", "camera", "actor", INPUT];

/// What a lane may be told from another by, each mark it has.
type Marks = BTreeMap<&'static str, String>;

/// Where the track of `facts` comes from, in a few words; `None` where nothing says it.
pub(super) fn source_of(facts: &TrackFacts, reader: &Reader<'_>) -> Option<String> {
    SOURCES.iter().find_map(|mark| mark_of(facts, reader, mark))
}

/// What each of `lanes` begins its line with, for those that share their name and what they hold with another.
pub(super) fn apart(lanes: &BTreeMap<LaneTrack, Words>, reader: &Reader<'_>) -> BTreeMap<LaneTrack, Vec<String>> {
    let mut alike: BTreeMap<(&str, &str), Vec<&TrackFacts>> = BTreeMap::new();
    for (lane, words) in lanes {
        let Some(facts) = reader.tracks.get(*lane) else { continue };
        let name = facts.path.last().unwrap_or(&facts.display);
        alike.entry((name.as_str(), words.what.as_str())).or_default().push(facts);
    }
    let mut told = BTreeMap::new();
    for of_one_name in alike.into_values().filter(|lanes| lanes.len() > 1) {
        let marks: Vec<Marks> = of_one_name.iter().map(|facts| marks_of(facts, reader)).collect();
        let differs = differing(&marks);
        for (facts, marks) in of_one_name.into_iter().zip(&marks) {
            let told_by = differs.iter().filter_map(|mark| marks.get(mark).cloned()).collect();
            told.insert(facts.lane(), told_by);
        }
    }
    told
}

/// The fewest of [MARKS], taken in their order, that tell as many of `lanes` apart as all of them do.
fn differing(lanes: &[Marks]) -> Vec<&'static str> {
    let parts = |by: &[&'static str]| -> usize {
        let of = |marks: &Marks| by.iter().map(|mark| marks.get(mark).cloned()).collect::<Vec<_>>();
        lanes.iter().map(of).collect::<BTreeSet<_>>().len()
    };
    let mut by = Vec::new();
    for mark in MARKS {
        let before = parts(&by);
        if before == lanes.len() {
            break;
        }
        by.push(mark);
        if parts(&by) == before {
            by.pop();
        }
    }
    by
}

/// Every mark of the track of `facts`.
fn marks_of(facts: &TrackFacts, reader: &Reader<'_>) -> Marks {
    MARKS.iter().filter_map(|mark| Some((*mark, mark_of(facts, reader, mark)?))).collect()
}

/// What the track of `facts` has as `mark`; `None` for nothing.
fn mark_of(facts: &TrackFacts, reader: &Reader<'_>, mark: &str) -> Option<String> {
    let text = match mark {
        BEFORE => {
            let (_, before) = facts.path.split_last()?;
            before.join(".")
        }
        INPUT => input_of(facts, reader)?,
        _ => facts.dimensions.iter().find(|(name, _)| name == mark)?.1.clone(),
    };
    (!text.is_empty()).then_some(text)
}

/// The name of the first track that the run of `facts` read; `None` for a recording.
fn input_of(facts: &TrackFacts, reader: &Reader<'_>) -> Option<String> {
    let record = reader.store.run_record(facts.run).ok()?;
    let input = record.inputs.first()?.tracks.first()?.identity.id();
    Some(reader.tracks.get(input)?.display.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes(of: &[&[(&'static str, &str)]]) -> Vec<Marks> {
        of.iter()
            .map(|marks| marks.iter().map(|(mark, text)| (*mark, (*text).to_owned())).collect())
            .collect()
    }

    #[test]
    fn lanes_are_told_apart_by_the_first_mark_that_differs() {
        let two = lanes(&[&[("device", "left"), ("bus", "i2c[0]")], &[("device", "right"), ("bus", "i2c[0]")]]);
        assert_eq!(differing(&two), ["device"], "the bus is the same");
    }

    #[test]
    fn a_mark_is_added_only_where_it_splits_more() {
        let three = lanes(&[
            &[("device", "left"), ("bus", "i2c[0]"), ("kind", "a")],
            &[("device", "left"), ("bus", "i2c[1]"), ("kind", "b")],
            &[("device", "right"), ("bus", "i2c[0]"), ("kind", "c")],
        ]);
        assert_eq!(differing(&three), ["device", "bus"], "two marks are enough");
    }

    #[test]
    fn a_lane_without_a_mark_is_told_from_one_with_it() {
        assert_eq!(differing(&lanes(&[&[], &[("file", "a.wav")]])), ["file"]);
    }

    #[test]
    fn lanes_of_one_source_stay_alike() {
        assert!(differing(&lanes(&[&[("device", "left")], &[("device", "left")]])).is_empty());
    }
}
