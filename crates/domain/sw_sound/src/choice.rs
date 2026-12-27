//! Which sound tracks are heard: those muted and those soloed (FILE-19).

use eventfull_core::TrackId;
use std::collections::BTreeSet;

/// The tracks muted and soloed, as the heads of a timeline show them.
///
/// Mute wins over solo on the same track. A solo of a track that is not among the sound tracks counts for nothing, so a
/// track taken out of the project never leaves the others silent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// The tracks that are silent.
    pub muted: BTreeSet<TrackId>,
    /// The tracks heard alone; with none, every track is heard.
    pub soloed: BTreeSet<TrackId>,
}

/// Why a track is silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silent {
    /// It is muted.
    Muted,
    /// Another track is soloed and it is not.
    OtherSolo,
}

impl Choice {
    /// Why `track` is silent among the sound tracks `among`; none for one that is heard.
    pub fn silent(&self, track: TrackId, among: &BTreeSet<TrackId>) -> Option<Silent> {
        if self.muted.contains(&track) {
            return Some(Silent::Muted);
        }
        let is_soloed = !self.soloed.is_disjoint(among);
        (is_soloed && !self.soloed.contains(&track)).then_some(Silent::OtherSolo)
    }

    /// The tracks of `among` that are silent.
    pub fn left_out(&self, among: &BTreeSet<TrackId>) -> BTreeSet<TrackId> {
        among.iter().copied().filter(|track| self.silent(*track, among).is_some()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TrackId; 3] = [TrackId(1), TrackId(2), TrackId(3)];

    fn choice(muted: &[u64], soloed: &[u64]) -> Choice {
        let set = |ids: &[u64]| ids.iter().copied().map(TrackId).collect();
        Choice { muted: set(muted), soloed: set(soloed) }
    }

    fn silent(choice: &Choice) -> [Option<Silent>; 3] {
        let among = BTreeSet::from(ALL);
        ALL.map(|track| choice.silent(track, &among))
    }

    #[test]
    fn without_a_choice_every_track_is_heard() {
        assert_eq!(silent(&Choice::default()), [None; 3]);
    }

    #[test]
    fn a_solo_leaves_out_all_others_and_several_are_heard_together() {
        let other = Some(Silent::OtherSolo);
        assert_eq!(silent(&choice(&[], &[2])), [other, None, other]);
        assert_eq!(silent(&choice(&[], &[2, 3])), [other, None, None]);
    }

    #[test]
    fn mute_wins_over_solo_on_the_same_track() {
        let (muted, other) = (Some(Silent::Muted), Some(Silent::OtherSolo));
        assert_eq!(silent(&choice(&[2], &[2])), [other, muted, other], "and its solo still leaves out the others");
        assert_eq!(silent(&choice(&[1], &[2])), [muted, None, other], "a muted track says so, not the solo");
    }

    #[test]
    fn a_solo_of_a_track_that_is_gone_silences_nothing() {
        assert_eq!(silent(&choice(&[], &[9])), [None; 3]);
        assert_eq!(choice(&[1], &[9]).left_out(&BTreeSet::from(ALL)), BTreeSet::from([TrackId(1)]));
    }
}
