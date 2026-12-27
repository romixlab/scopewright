//! What the playhead did while a film was made: a new entry when it jumps, starts, stops, changes its speed or what sounds, and
//! none while it only moves on.

use std::collections::VecDeque;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_picture_api::video::{ClipSpan, ShownStretch, Speed};
use sw_video::{Heard, Sounds};
use ww_si::Nanos;

use super::notes::Playing;

/// How far the playhead may be from where it is expected before that is a jump, in recorded time at the recorded speed: the
/// player and the window have a clock each.
const JUMP_MIN: Nanos<u64> = Nanos::new(60_000_000);

/// The shortest time between two entries of a playhead that somebody drags.
const DRAGGED: Nanos<u64> = Nanos::new(200_000_000);

/// Most entries kept for the sound that is not written yet; the oldest go.
const HEARD_MAX: usize = 1_024;

/// The entries of a film.
#[derive(Default)]
pub(super) struct Plays {
    heard: VecDeque<Heard>,
    /// The last entry, with a playhead that may be nowhere.
    last: Option<(ClipSpan, Playing)>,
}

impl Plays {
    /// Takes what `playing` says of the moment `film`; the stretch that begins there, when one does.
    pub(super) fn pass(&mut self, film: ClipSpan, playing: Playing) -> Option<ShownStretch> {
        if self.last.as_ref().is_some_and(|(from, last)| goes_on((*from, last), (film, &playing))) {
            return None;
        }
        let stretch = ShownStretch { from: film, playhead: playing.at, speed: playing.speed };
        self.last = Some((film, playing.clone()));
        if self.heard.len() >= HEARD_MAX {
            self.heard.pop_front();
        }
        self.heard.push_back(Heard {
            from: film,
            playhead: playing.at.unwrap_or(SessionTime::new(Nanos::new(0))),
            speed: playing.speed,
            sounds: if playing.at.is_some() { playing.sounds } else { Sounds::Nothing },
        });
        Some(stretch)
    }

    /// The entries that count from `from` on, in their order.
    pub(super) fn heard(&mut self, from: ClipSpan) -> &[Heard] {
        while self.heard.get(1).is_some_and(|next| next.from <= from) {
            self.heard.pop_front();
        }
        self.heard.make_contiguous()
    }
}

/// Whether `now` is what the entry `last` leads to.
fn goes_on((from, last): (ClipSpan, &Playing), (film, now): (ClipSpan, &Playing)) -> bool {
    let since = film.get().saturating_sub(from.get());
    if now.speed != last.speed || now.sounds != last.sounds {
        return false;
    }
    let (Some(began), Some(at)) = (last.at, now.at) else {
        return last.at == now.at;
    };
    if now.speed.times == 0 {
        // the next pass at rest tells where it was let go
        return at == began || since < DRAGGED.get();
    }
    let Speed { times, over } = now.speed;
    let moved = i128::from(since) * i128::from(times) / i128::from(over.max(1));
    let off = i128::from(at.raw()) - i128::from(began.raw()) - moved;
    let jump = u128::from(JUMP_MIN.get()) * u128::from(times.unsigned_abs()) / u128::from(over.max(1));
    off.unsigned_abs() <= jump.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use sw_api::sw_api_types::TrackId;

    const MS: i64 = 1_000_000;

    fn film(ms: u64) -> ClipSpan {
        ClipSpan::new(ms * 1_000_000)
    }

    fn playing(ms: i64, times: i16) -> Playing {
        let sounds = if times == 1 {
            Sounds::AllBut(Arc::default())
        } else {
            Sounds::Nothing
        };
        Playing {
            at: Some(SessionTime::new(Nanos::new(ms * MS))),
            speed: Speed { times, over: 1 },
            sounds,
        }
    }

    #[test]
    fn a_playhead_that_only_moves_on_makes_one_entry() {
        let mut plays = Plays::default();
        assert!(plays.pass(film(0), playing(500, 0)).is_some());
        assert!(plays.pass(film(300), playing(500, 0)).is_none(), "it stands");
        assert!(plays.pass(film(400), playing(500, 1)).is_some(), "it starts");
        for ms in 1..100_u32 {
            // the player's clock is a little off, now here, now there
            let off = i64::from(ms % 3) * 10;
            let at = playing(500 + i64::from(ms) * 16 + off, 1);
            assert!(plays.pass(film(400 + u64::from(ms) * 16), at).is_none(), "{ms}");
        }
        assert!(plays.pass(film(2_000), playing(9_000, 1)).is_some(), "it jumps");
        assert!(plays.pass(film(2_100), playing(9_100, 2)).is_some(), "it runs faster");
        assert!(plays.pass(film(2_200), playing(9_300, 0)).is_some(), "it stops");
        assert_eq!(plays.heard(film(0)).len(), 5);
    }

    #[test]
    fn a_track_muted_as_it_plays_makes_an_entry() {
        let mut plays = Plays::default();
        assert!(plays.pass(film(0), playing(0, 1)).is_some());
        assert!(plays.pass(film(100), playing(100, 1)).is_none(), "it plays on");
        let muted = Playing {
            sounds: Sounds::AllBut(Arc::new(BTreeSet::from([TrackId(7)]))),
            ..playing(200, 1)
        };
        assert!(plays.pass(film(200), muted.clone()).is_some(), "the film goes on without the track");
        assert_eq!(plays.heard(film(200)).first().map(|heard| &heard.sounds), Some(&muted.sounds));
    }

    #[test]
    fn a_dragged_playhead_makes_few_entries_and_ends_where_it_was_let_go() {
        let mut plays = Plays::default();
        let made = (0..60_u32)
            .filter(|n| plays.pass(film(u64::from(*n) * 16), playing(i64::from(*n), 0)).is_some())
            .count();
        assert!((4..=6).contains(&made), "{made} in a second");
        let end = plays.pass(film(2_000), playing(59, 0)).expect("where it was let go");
        assert_eq!(end.playhead, playing(59, 0).at);
    }

    #[test]
    fn the_entry_that_counts_at_a_moment_stays() {
        let mut plays = Plays::default();
        for (at, times) in [(0, 0), (100, 1), (200, 2)] {
            plays.pass(film(at), playing(0, times));
        }
        let from = |heard: &[Heard]| heard.iter().map(|heard| heard.from).collect::<Vec<_>>();
        assert_eq!(from(plays.heard(film(150))), [film(100), film(200)]);
        assert_eq!(from(plays.heard(film(900))), [film(200)]);
    }
}
