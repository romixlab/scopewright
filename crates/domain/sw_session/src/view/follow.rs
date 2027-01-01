//! Whom the person follows (AI-5): one agent or program at a time, paused while the person's own hand is on the view.

use super::{Mover, View};
use sw_api_types::{ActorId, SessionTime};
use sw_view_api::{Following, ViewError};

/// Where the actor followed put the playhead; `None` where it took it away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayheadPut(pub Option<SessionTime>);

/// How the view follows the actor it follows.
#[derive(Debug, Default)]
pub(super) struct Follow {
    /// The person moved the view by hand since: its moves are refused until the person goes on.
    is_paused: bool,
    /// The person's hand does not pause it: the view is the actor's own to move.
    is_lasting: bool,
    /// Where it put the playhead, until the timeline takes it.
    playhead: Option<PlayheadPut>,
}

impl View {
    /// Takes the moves of `actor` into the person's view in place of those of another, or stops taking them. One paused goes
    /// on. One followed is present.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when [sw_view_api::PRESENCE_MAX] other actors are present.
    pub fn follow(&mut self, actor: ActorId, on: bool) -> Result<(), ViewError> {
        let was_followed = self.following().is_some_and(|now| now.actor == actor);
        if on {
            self.present_mut(actor)?;
            for (id, present) in &mut self.present {
                present.followed = *id == actor;
            }
        } else if let Some(present) = self.present.get_mut(&actor) {
            (present.followed, present.led) = (false, false);
        }
        if on || was_followed {
            self.follow = Follow::default();
        }
        Ok(())
    }

    /// As [Self::follow], and it goes on also after the person moved the view by hand.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when [sw_view_api::PRESENCE_MAX] other actors are present.
    pub fn follow_lasting(&mut self, actor: ActorId) -> Result<(), ViewError> {
        self.follow(actor, true)?;
        self.follow.is_lasting = true;
        Ok(())
    }

    /// Whom the view follows, paused or not.
    pub fn following(&self) -> Option<Following> {
        let (actor, _) = self.present.iter().find(|(_, present)| present.followed)?;
        Some(Following { actor: *actor, is_paused: self.follow.is_paused })
    }

    /// The person moved the playhead or the view by hand: whoever they follow moves it no more until [Self::follow] goes on.
    /// Whether one could until now.
    pub fn pause_follow(&mut self) -> bool {
        let could_move = !self.follow.is_lasting && self.following().is_some_and(|now| !now.is_paused);
        if could_move {
            self.follow = Follow { is_paused: true, ..Follow::default() };
        }
        could_move
    }

    /// Where the actor followed put the playhead since the last call, or where the project opens: the timeline goes there.
    pub fn take_playhead(&mut self) -> Option<PlayheadPut> {
        let opens = self.opens.take().map(|at| PlayheadPut(Some(at)));
        self.follow.playhead.take().or(opens)
    }

    /// Whether the person's hand paused the moves of the actor followed.
    pub(super) const fn is_follow_paused(&self) -> bool {
        self.follow.is_paused
    }

    /// Notes that `by` put the playhead `at`, for the timeline to go there when the person follows them. What another put
    /// there before counts no more.
    pub(super) fn playhead_put(&mut self, by: Mover, at: Option<SessionTime>) {
        let is_followed = self.following().is_some_and(|now| now.actor == by.actor && !now.is_paused);
        self.follow.playhead = is_followed.then_some(PlayheadPut(at));
        self.opens = None;
    }

    /// Forgets how it followed an actor that left.
    pub(super) fn follow_left(&mut self) {
        if self.following().is_none() {
            self.follow = Follow::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cursor, Mover, View};
    use super::PlayheadPut;
    use sw_api_types::{ActorId, ActorKind, SessionTime};
    use sw_view_api::{Following, ViewError};
    use ww_si::Nanos;

    const PERSON: Mover = Mover { actor: ActorId(1), kind: ActorKind::Person };
    const AGENT: Mover = Mover { actor: ActorId(2), kind: ActorKind::Agent };
    const PROGRAM: Mover = Mover { actor: ActorId(3), kind: ActorKind::Tool };

    fn at(nanos: i64) -> Option<SessionTime> {
        Some(SessionTime::new(Nanos::new(nanos)))
    }

    fn put(view: &mut View, by: Mover, nanos: i64) -> Result<(), ViewError> {
        view.set_cursor(by, Cursor::Playhead, at(nanos))
    }

    fn following(view: &View) -> Option<(ActorId, bool)> {
        view.following().map(|Following { actor, is_paused }| (actor, is_paused))
    }

    #[test]
    fn following_another_ends_the_first() {
        let mut view = View::default();
        assert_eq!(following(&view), None, "off at first");
        view.follow(AGENT.actor, true).expect("room");
        put(&mut view, AGENT, 1).expect("followed");
        view.follow(PROGRAM.actor, true).expect("room");
        assert_eq!(following(&view), Some((PROGRAM.actor, false)));
        put(&mut view, PROGRAM, 2).expect("followed");
        assert_eq!(put(&mut view, AGENT, 3), Err(ViewError::NotFollowed), "one at a time");
        view.follow(AGENT.actor, false).expect("it is not followed");
        put(&mut view, PROGRAM, 4).expect("the end of another's is not its own");
    }

    #[test]
    fn the_timeline_is_told_once_where_the_project_opens() {
        let mut view = View::default();
        let at = SessionTime::new(Nanos::new(5));
        view.opens_at(at);
        view.keep_present(&[]); // whoever leaves as it opens takes nothing along
        assert_eq!(view.take_playhead(), Some(PlayheadPut(Some(at))));
        assert_eq!(view.take_playhead(), None);
        assert_eq!(view.get().cursors.playhead, Some(at));
    }

    #[test]
    fn a_hand_does_not_pause_an_actor_whose_own_view_it_is() {
        let mut view = View::default();
        view.follow_lasting(PROGRAM.actor).expect("room");
        assert!(!view.pause_follow(), "it goes on");
        put(&mut view, PROGRAM, 1).expect("still followed");
        assert_eq!(following(&view), Some((PROGRAM.actor, false)));
        view.follow(AGENT.actor, true).expect("room");
        assert!(view.pause_follow(), "the next one is paused as any other");
    }

    #[test]
    fn a_hand_pauses_following_until_the_person_goes_on() {
        let mut view = View::default();
        assert!(!view.pause_follow(), "nobody is followed");
        view.follow(AGENT.actor, true).expect("room");
        assert!(view.pause_follow());
        assert!(!view.pause_follow(), "said once");
        assert_eq!(put(&mut view, AGENT, 1), Err(ViewError::NotFollowed));
        assert_eq!(following(&view), Some((AGENT.actor, true)), "still the one to go on with");
        view.follow(AGENT.actor, true).expect("room");
        put(&mut view, AGENT, 2).expect("it goes on");
    }

    #[test]
    fn a_follow_paused_is_not_paused_for_the_next_one() {
        let mut view = View::default();
        view.follow(AGENT.actor, true).expect("room");
        view.pause_follow();
        assert!(view.keep_present(&[PROGRAM.actor]), "the agent left");
        assert_eq!(following(&view), None);
        view.follow(PROGRAM.actor, true).expect("room");
        put(&mut view, PROGRAM, 1).expect("followed anew");
        view.pause_follow();
        view.follow(PROGRAM.actor, false).expect("ended");
        view.follow(AGENT.actor, true).expect("room");
        put(&mut view, AGENT, 2).expect("followed anew");
    }

    #[test]
    fn the_timeline_takes_the_playhead_of_the_one_followed_once() {
        let mut view = View::default();
        put(&mut view, PERSON, 1).expect("the person's");
        assert_eq!(view.take_playhead(), None, "the timeline is there already");
        view.follow(AGENT.actor, true).expect("room");
        put(&mut view, AGENT, 2).expect("followed");
        assert_eq!(view.take_playhead(), Some(PlayheadPut(at(2))));
        assert_eq!(view.take_playhead(), None, "once");
        put(&mut view, AGENT, 3).expect("followed");
        put(&mut view, PERSON, 4).expect("the person's");
        assert_eq!(view.take_playhead(), None, "the person's counts");
        put(&mut view, AGENT, 5).expect("followed");
        view.pause_follow();
        assert_eq!(view.take_playhead(), None, "the hand counts");
    }

    #[test]
    fn a_script_that_play_started_moves_no_playhead_of_the_timeline() {
        let mut view = View::default();
        view.lead(PROGRAM.actor).expect("room");
        put(&mut view, PROGRAM, 1).expect("play started it");
        assert_eq!(view.take_playhead(), None);
        view.follow(AGENT.actor, true).expect("room");
        view.pause_follow();
        put(&mut view, PROGRAM, 2).expect("a hand that pauses following leaves the scripts of play alone");
    }
}
