//! The questions that wait before they are put again: one a person refused, longer each time, and one its caller took back.

use crate::tile::Tile;
use sw_api_types::{ActorId, SessionSpan, SessionTime};
use ww_si::Nanos;

/// How long a question waits after its first refusal; twice as long after each more. One that its caller took back is put
/// at most once in this time.
const WAIT_FIRST: SessionSpan = Nanos::new(10_000_000_000);

/// The longest a refused question waits, and how long after its wait a refusal still counts.
const WAIT_MAX: SessionSpan = Nanos::new(1_280_000_000_000);

/// Most questions kept; one more drops the one whose wait ends first.
const REFUSED_MAX: usize = 256;

/// Whose question it is; a script's is its starter's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    /// A person: no question of theirs ever waits.
    Person,
    /// The agent of this name in this tile: the next one of its name in another tile is another one.
    Tile(ActorId, Tile),
    /// An agent or a tool in no tile. Nothing but the name it gives itself tells one from the next, so all count as one.
    NoTile,
}

/// A question, whatever its arguments: who asks, for which command on which device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) asker: Asker,
    pub(crate) path: String,
}

struct Refused {
    question: Question,
    /// How long it waits since the last refusal; 0 for one that was only taken back.
    wait: SessionSpan,
    until: SessionTime,
}

/// Why a question is not put now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Waits {
    pub(crate) until: SessionTime,
    /// A person refused it lately; else its caller took it back.
    pub(crate) is_refused: bool,
}

/// The questions a person refused lately, and those taken back.
#[derive(Default)]
pub(crate) struct Refusals {
    refused: Vec<Refused>,
}

impl Refusals {
    /// Notes that a person refused `question` at `now`. One that was put before its wait began, beside the one refused,
    /// makes the wait no longer.
    pub(crate) fn refused(&mut self, question: Question, now: SessionTime) {
        if question.asker == Asker::Person {
            return;
        }
        self.refused.retain(|r| r.until.checked_add(WAIT_MAX).is_some_and(|end| now < end));
        let known = self.refused.iter().position(|r| r.question == question);
        let wait = match known.map(|at| self.refused.remove(at)) {
            Some(running) if now < running.until && running.wait > Nanos::new(0) => return self.refused.push(running),
            Some(over) => over.wait.saturating_add(over.wait).clamp(WAIT_FIRST, WAIT_MAX),
            None => WAIT_FIRST,
        };
        let Some(until) = now.checked_add(wait) else { return };
        self.keep(Refused { question, wait, until });
    }

    /// Notes that whoever put `question` at `asked` took it back before the person answered. It makes the wait of a
    /// refusal no longer.
    pub(crate) fn taken_back(&mut self, question: Question, asked: SessionTime) {
        if question.asker == Asker::Person {
            return;
        }
        let Some(until) = asked.checked_add(WAIT_FIRST) else { return };
        match self.refused.iter_mut().find(|r| r.question == question) {
            Some(known) => known.until = known.until.max(until),
            None => self.keep(Refused { question, wait: Nanos::new(0), until }),
        }
    }

    fn keep(&mut self, refused: Refused) {
        if self.refused.len() >= REFUSED_MAX {
            let first = self.refused.iter().enumerate().min_by_key(|(_, r)| r.until).map(|(at, _)| at);
            first.map(|at| self.refused.remove(at));
        }
        self.refused.push(refused);
    }

    /// Notes that a person approved `question`: it is put again at once.
    pub(crate) fn approved(&mut self, question: &Question) {
        self.refused.retain(|r| r.question != *question);
    }

    /// Forgets what was refused to `asker`: each question of it is put again at once.
    pub(crate) fn forget(&mut self, asker: Asker) {
        self.refused.retain(|r| r.question.asker != asker);
    }

    /// Whether a person refused `question` and neither approved it nor let its asker go on since, also once its wait is over.
    pub(crate) fn is_refused(&self, question: &Question) -> bool {
        self.refused.iter().any(|r| r.question == *question && r.wait > Nanos::new(0))
    }

    /// Until when `question` waits, and why; `None` when it may be put at `now`.
    pub(crate) fn waits(&self, question: &Question, now: SessionTime) -> Option<Waits> {
        let refused = self.refused.iter().find(|r| r.question == *question)?;
        (now < refused.until).then_some(Waits { until: refused.until, is_refused: refused.wait > Nanos::new(0) })
    }
}

#[cfg(test)]
mod tests {
    use super::{Asker, Question, REFUSED_MAX, Refusals};
    use crate::tests::at;
    use sw_api_types::SessionTime;

    fn question(path: &str) -> Question {
        Question { asker: Asker::NoTile, path: path.to_owned() }
    }

    fn until(refusals: &Refusals, asked: &Question, now: SessionTime) -> Option<SessionTime> {
        refusals.waits(asked, now).map(|waits| waits.until)
    }

    #[test]
    fn a_refused_question_waits_longer_each_time() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        assert_eq!(until(&refusals, &asked, at(0)), None);
        refusals.refused(asked.clone(), at(0));
        refusals.refused(asked.clone(), at(1));
        assert_eq!(until(&refusals, &asked, at(9)), Some(at(10)), "one put beside it makes it no longer");
        assert_eq!(until(&refusals, &question("session.open"), at(9)), None, "another question");
        assert_eq!(until(&refusals, &asked, at(10)), None);
        refusals.refused(asked.clone(), at(10));
        assert_eq!(until(&refusals, &asked, at(11)), Some(at(30)));
        let mut now = at(30);
        for _ in 0..20 {
            refusals.refused(asked.clone(), now);
            now = until(&refusals, &asked, now).expect("it waits");
        }
        refusals.refused(asked.clone(), now);
        assert_eq!(until(&refusals, &asked, now), now.checked_add(super::WAIT_MAX), "never longer");
    }

    #[test]
    fn a_question_starts_anew_after_a_yes_or_a_long_time() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        refusals.refused(asked.clone(), at(0));
        refusals.approved(&asked);
        assert_eq!(until(&refusals, &asked, at(1)), None);
        refusals.refused(asked.clone(), at(1));
        refusals.refused(asked.clone(), at(5_000));
        assert_eq!(until(&refusals, &asked, at(5_001)), Some(at(5_010)));
    }

    #[test]
    fn a_question_that_is_taken_back_is_put_once_in_ten_seconds() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        refusals.taken_back(asked.clone(), at(0));
        let waits = refusals.waits(&asked, at(1)).expect("it waits");
        assert!(waits.until == at(10) && !waits.is_refused, "nobody refused it: {waits:?}");
        assert_eq!(until(&refusals, &question("session.open"), at(1)), None, "another question");
        refusals.taken_back(asked.clone(), at(10));
        refusals.taken_back(asked.clone(), at(20));
        assert_eq!(until(&refusals, &asked, at(21)), Some(at(30)), "the wait does not grow");
        assert_eq!(until(&refusals, &asked, at(30)), None);
        refusals.refused(asked.clone(), at(30));
        assert_eq!(until(&refusals, &asked, at(31)), Some(at(40)), "the first refusal");
        refusals.taken_back(asked.clone(), at(29));
        assert!(refusals.waits(&asked, at(31)).is_some_and(|waits| waits.until == at(40) && waits.is_refused));
        refusals.refused(asked.clone(), at(40));
        assert_eq!(until(&refusals, &asked, at(41)), Some(at(60)), "the second one");
    }

    #[test]
    fn a_refusal_beside_a_question_that_was_taken_back_counts() {
        let (mut refusals, asked) = (Refusals::default(), question("layouts.load"));
        refusals.taken_back(asked.clone(), at(0));
        refusals.refused(asked.clone(), at(5));
        assert!(refusals.waits(&asked, at(6)).is_some_and(|waits| waits.until == at(15) && waits.is_refused));
    }

    #[test]
    fn a_persons_question_never_waits() {
        let mut refusals = Refusals::default();
        let asked = Question { asker: Asker::Person, ..question("layouts.load") };
        refusals.refused(asked.clone(), at(0));
        refusals.taken_back(asked.clone(), at(0));
        assert_eq!(refusals.waits(&asked, at(0)), None);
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
