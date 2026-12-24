//! What a person refused: the same question of the same actor waits before it is put again, longer each time.

use crate::tile::Tile;
use sw_api_types::{ActorId, SessionSpan, SessionTime};
use ww_si::Nanos;

/// How long a question waits after its first refusal; twice as long after each more.
const WAIT_FIRST: SessionSpan = Nanos::new(10_000_000_000);

/// The longest a refused question waits, and how long after its wait a refusal still counts.
const WAIT_MAX: SessionSpan = Nanos::new(1_280_000_000_000);

/// Most refused questions kept; one more drops the one whose wait ends first.
const REFUSED_MAX: usize = 256;

/// A question, whatever its arguments: who asks, a script as its starter, for which command on which device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) of: ActorId,
    /// The tile that one runs in: the next agent of its name in another tile is another one.
    pub(crate) tile: Option<Tile>,
    pub(crate) path: String,
}

struct Refused {
    question: Question,
    wait: SessionSpan,
    until: SessionTime,
}

/// The questions a person refused lately.
#[derive(Default)]
pub(crate) struct Refusals {
    refused: Vec<Refused>,
}

impl Refusals {
    /// Notes that a person refused `question` at `now`. One that was put before its wait began, beside the one refused,
    /// makes the wait no longer.
    pub(crate) fn refused(&mut self, question: Question, now: SessionTime) {
        self.refused.retain(|r| r.until.checked_add(WAIT_MAX).is_some_and(|end| now < end));
        let known = self.refused.iter().position(|r| r.question == question);
        let wait = match known.map(|at| self.refused.remove(at)) {
            Some(running) if now < running.until => return self.refused.push(running),
            Some(over) => over.wait.saturating_add(over.wait).min(WAIT_MAX),
            None => WAIT_FIRST,
        };
        let Some(until) = now.checked_add(wait) else { return };
        if self.refused.len() >= REFUSED_MAX {
            let first = self.refused.iter().enumerate().min_by_key(|(_, r)| r.until).map(|(at, _)| at);
            first.map(|at| self.refused.remove(at));
        }
        self.refused.push(Refused { question, wait, until });
    }

    /// Notes that a person approved `question`: it is put again at once.
    pub(crate) fn approved(&mut self, question: &Question) {
        self.refused.retain(|r| r.question != *question);
    }

    /// Forgets what was refused to `actor`: each question of it is put again at once.
    pub(crate) fn forget(&mut self, actor: ActorId) {
        self.refused.retain(|r| r.question.of != actor);
    }

    /// Until when `question` waits; `None` when it may be put at `now`.
    pub(crate) fn waits(&self, question: &Question, now: SessionTime) -> Option<SessionTime> {
        let refused = self.refused.iter().find(|r| r.question == *question)?;
        (now < refused.until).then_some(refused.until)
    }
}

#[cfg(test)]
mod tests {
    use super::{Question, REFUSED_MAX, Refusals};
    use crate::tests::{agent, at};

    fn question(path: &str) -> Question {
        Question { of: agent().id, tile: None, path: path.to_owned() }
    }

    #[test]
    fn a_refused_question_waits_longer_each_time() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        assert_eq!(refusals.waits(&asked, at(0)), None);
        refusals.refused(asked.clone(), at(0));
        refusals.refused(asked.clone(), at(1));
        assert_eq!(refusals.waits(&asked, at(9)), Some(at(10)), "one put beside it makes it no longer");
        assert_eq!(refusals.waits(&question("session.open"), at(9)), None, "another question");
        assert_eq!(refusals.waits(&asked, at(10)), None);
        refusals.refused(asked.clone(), at(10));
        assert_eq!(refusals.waits(&asked, at(11)), Some(at(30)));
        let mut now = at(30);
        for _ in 0..20 {
            refusals.refused(asked.clone(), now);
            now = refusals.waits(&asked, now).expect("it waits");
        }
        refusals.refused(asked.clone(), now);
        assert_eq!(refusals.waits(&asked, now), now.checked_add(super::WAIT_MAX), "never longer");
    }

    #[test]
    fn a_question_starts_anew_after_a_yes_or_a_long_time() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        refusals.refused(asked.clone(), at(0));
        refusals.approved(&asked);
        assert_eq!(refusals.waits(&asked, at(1)), None);
        refusals.refused(asked.clone(), at(1));
        refusals.refused(asked.clone(), at(5_000));
        assert_eq!(refusals.waits(&asked, at(5_001)), Some(at(5_010)));
    }

    #[test]
    fn the_refused_questions_are_bounded() {
        let mut refusals = Refusals::default();
        for number in 0..=REFUSED_MAX {
            refusals.refused(question(&number.to_string()), at(0));
        }
        assert_eq!(refusals.refused.len(), REFUSED_MAX);
    }
}
