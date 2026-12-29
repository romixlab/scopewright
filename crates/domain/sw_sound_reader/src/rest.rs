//! What of a sound file is damaged or left out, in sentences.

use eventfull_reader_module::api::{LeftOutOwned, RestOwned, Short};
use sw_sound_files::{Damage, Head};

use crate::SOUND;
use crate::pour::{Gaps, Poured};

/// What `damage` leaves out, apart from the parts of the sound that are missing: those have a place, which is told once they
/// are met.
pub(crate) fn damage_sentences(damage: Damage) -> Vec<String> {
    let mut said = Vec::new();
    if damage.has_picture {
        said.push("The picture of the film is left out.".to_owned());
    }
    if damage.has_more {
        said.push("The file holds more sounds. Only the first is read.".to_owned());
    }
    if damage.is_cut {
        said.push("The file ends before its sound does. What is there is read.".to_owned());
    }
    if damage.skipped.get() > 0 {
        said.push(format!("{} bytes of the file are damaged or no sound, and are left out.", damage.skipped.get()));
    }
    said
}

/// What only reading the file of `head` showed: its damage was `first` when it opened and is `last` at its end.
pub(crate) fn rest(head: &Head, (first, last): (Damage, Damage), poured: &Poured) -> RestOwned {
    let short = head.samples.filter(|_| poured.is_short).map(|stated| {
        let there = poured.end.get();
        format!("The file ends before its sound does: {there} of {} samples are there.", stated.get())
    });
    let is_short = short.is_some();
    let later = Damage {
        skipped: last.skipped.checked_sub(first.skipped).unwrap_or_default(),
        losses: last.losses,
        is_cut: last.is_cut && !first.is_cut && !is_short,
        has_more: last.has_more && !first.has_more,
        has_picture: last.has_picture && !first.has_picture,
    };
    // the sentence of the missing end goes first, where the track names it
    let mut said: Vec<String> = short.into_iter().chain(damage_sentences(later)).collect();
    said.extend(missing(&poured.gaps, last, head.shape.rate.get()));
    if poured.is_over {
        said.push("The file holds more samples than it states. Those after the last stated one are left out.".to_owned());
    }
    RestOwned {
        notes: vec![],
        left_out: said.into_iter().map(|text| LeftOutOwned { text, at: None }).collect(),
        short: if is_short {
            vec![Short { recording: 0, track: SOUND, left_out: 0 }]
        } else {
            vec![]
        },
    }
}

/// The sentence on the parts of a sound of `rate` samples a second that are missing.
fn missing(gaps: &Gaps, damage: Damage, rate: u32) -> Option<String> {
    let count = gaps.count.get();
    if count == 0 {
        let losses = damage.losses.get();
        return (losses > 0).then(|| format!("The sound is damaged in places ({losses}), and no sample is missing."));
    }
    let seconds = |at: u64| format!("{:.3} s", at as f64 / f64::from(rate));
    let places: Vec<String> = gaps.first.iter().map(|at| seconds(at.get())).collect();
    let places = places.join(", ");
    let more = if count > gaps.first.len() as u64 { " and later" } else { "" };
    let lost = gaps.samples.get();
    let gaps = if count == 1 { "1 gap".to_owned() } else { format!("{count} gaps") };
    Some(format!(
        "Sound is damaged or missing at {places}{more}: {gaps}, {lost} samples in all. What follows keeps its time."
    ))
}

#[cfg(test)]
mod tests {
    use super::{damage_sentences, missing};
    use crate::pour::Gaps;
    use sw_sound_files::Damage;
    use ww_si::{Bytes, Count, Index};

    #[test]
    fn missing_parts_are_named_with_their_places() {
        let mut gaps = Gaps::default();
        assert_eq!(missing(&gaps, Damage::default(), 8000), None);
        let losses = Damage { losses: Count::new(2), ..Damage::default() };
        assert_eq!(
            missing(&gaps, losses, 8000).as_deref(),
            Some("The sound is damaged in places (2), and no sample is missing.")
        );
        gaps.add(Index::new(4000), Count::new(10));
        assert_eq!(
            missing(&gaps, losses, 8000).as_deref(),
            Some("Sound is damaged or missing at 0.500 s: 1 gap, 10 samples in all. What follows keeps its time.")
        );
        gaps.add(Index::new(4010), Count::new(5));
        let text = missing(&gaps, losses, 8000).expect("a gap");
        assert!(text.contains("0.500 s: 1 gap, 15 samples"), "it goes on: {text}");
        (0..20).for_each(|_| gaps.add(Index::new(8000), Count::new(1)));
        let text = missing(&gaps, losses, 8000).expect("gaps");
        assert!(text.contains("1.000 s and later: 21 gaps, 35 samples"), "{text}");
    }
    /// A job's phase says each of these in a few words, so none of them may be lost on the way.
    #[test]
    fn each_sentence_is_known_in_few_words() {
        let every = Damage {
            skipped: Bytes::new(12),
            losses: Count::new(2),
            is_cut: true,
            has_more: true,
            has_picture: true,
        };
        let mut gaps = Gaps::default();
        let mut said = damage_sentences(every);
        said.extend(missing(&gaps, every, 8000));
        gaps.add(Index::new(4000), Count::new(10));
        said.extend(missing(&gaps, every, 8000));
        assert_eq!(said.len(), 6, "each kind of damage: {said:?}");
        for sentence in &said {
            assert!(sw_sound_files::in_few_words(&[sentence]).is_some(), "not known: {sentence}");
        }
    }
}
