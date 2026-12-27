//! What a tour adds to the shared view (SCR-13): the caption under the timeline, the wait for the person's Next, and how the
//! timeline plays, for the play that goes on after it.
//!
//! The wait keeps the waker of the call that waits, not a channel: the call looks here whenever it is woken.

use core::task::{Context, Poll, Waker};
use sw_api_types::ActorId;
use sw_view_api::{CAPTION_MAX, CaptionOwned, PlayCourse, PlayTold};
use ww_api::prelude::MaxLen;

/// A text of the strip under the timeline.
pub(crate) type Text = MaxLen<String, CAPTION_MAX>;

/// Which wait for Next of a session, counted from its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitNumber(u64);

/// A text and who set it.
#[derive(Debug)]
struct Said {
    text: Text,
    by: ActorId,
}

/// A call that waits for Next.
#[derive(Debug)]
struct Wait {
    number: WaitNumber,
    said: Said,
    /// The play it paused.
    paused: Option<PlayCourse>,
    /// The timeline told since that it paused.
    is_paused: bool,
    waker: Option<Waker>,
}

/// What Next ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pressed {
    /// Who waited.
    pub(crate) by: ActorId,
    /// The play to go on with; `None` where nothing played, or the person plays by now.
    pub(crate) goes_on: Option<PlayCourse>,
}

/// The caption, the wait and the play of one session.
#[derive(Debug, Default)]
pub(crate) struct Tour {
    said: Option<Said>,
    /// Its text stands before `said` while it waits.
    wait: Option<Wait>,
    /// How many waits there were.
    waits: u64,
    /// The wait that Next ended last.
    pressed: Option<WaitNumber>,
    /// How the timeline plays; `None` while it does not.
    course: Option<PlayCourse>,
}

impl Tour {
    /// What the strip shows.
    pub(crate) fn caption(&self) -> Option<CaptionOwned> {
        let waits = self.wait.as_ref().map(|wait| (&wait.said, true));
        let (said, waits) = waits.or_else(|| Some((self.said.as_ref()?, false)))?;
        Some(CaptionOwned { text: said.text.clone(), waits, by: said.by })
    }

    /// Sets the caption in place of the one before; an empty text takes it away.
    pub(crate) fn say(&mut self, by: ActorId, text: Text) {
        self.said = (!text.trim().is_empty()).then_some(Said { text, by });
    }

    /// Lets `by` wait for Next under `text`; `None` while another waits.
    pub(crate) fn wait(&mut self, by: ActorId, text: Text) -> Option<WaitNumber> {
        if self.wait.is_some() {
            return None;
        }
        self.waits += 1;
        let number = WaitNumber(self.waits);
        self.wait = Some(Wait {
            number,
            said: Said { text, by },
            paused: self.course,
            is_paused: false,
            waker: None,
        });
        Some(number)
    }

    /// Whether the timeline plays.
    pub(crate) const fn plays(&self) -> bool {
        self.course.is_some()
    }

    /// Ready once the wait `number` is over: true when Next ended it.
    pub(crate) fn poll(&mut self, number: WaitNumber, cx: &Context<'_>) -> Poll<bool> {
        match &mut self.wait {
            Some(wait) if wait.number == number => {
                wait.waker = Some(cx.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(self.pressed == Some(number)),
        }
    }

    /// Ends the wait `number`, whose call is gone; whether it was there.
    pub(crate) fn end_wait(&mut self, number: WaitNumber) -> bool {
        self.end_if(|wait| wait.number == number).is_some()
    }

    /// Presses Next; `None` while nobody waits.
    pub(crate) fn press(&mut self) -> Option<Pressed> {
        let wait = self.end_if(|_| true)?;
        self.pressed = Some(wait.number);
        // paused and playing again: the person did that, and theirs goes on
        let is_persons = wait.is_paused && self.plays();
        Some(Pressed {
            by: wait.said.by,
            goes_on: wait.paused.filter(|_| !is_persons),
        })
    }

    /// Takes how the timeline plays. `is_at_end`: it paused by itself, before it was asked to.
    pub(crate) fn told(&mut self, told: &PlayTold, is_at_end: bool) {
        self.course = match told {
            PlayTold::Paused => None,
            PlayTold::Playing(course) | PlayTold::Corrected(course) => Some(*course),
        };
        if let Some(wait) = self.wait.as_mut().filter(|_| *told == PlayTold::Paused) {
            wait.is_paused = true;
            if is_at_end {
                wait.paused = None;
            }
        }
    }

    /// Drops the caption and the wait of an actor that is not `connected`; whether there was one.
    pub(crate) fn keep(&mut self, connected: &[ActorId]) -> bool {
        let has_left = |said: &Said| !connected.contains(&said.by);
        let said = self.said.take_if(|said| has_left(said)).is_some();
        self.end_if(|wait| has_left(&wait.said)).is_some() || said
    }

    /// Ends the wait when it `is_over`, and wakes its call.
    fn end_if(&mut self, is_over: impl FnOnce(&Wait) -> bool) -> Option<Wait> {
        let mut wait = self.wait.take_if(|wait| is_over(wait))?;
        if let Some(waker) = wait.waker.take() {
            waker.wake();
        }
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Asked, Cursor, Mover, PlayAsk, View};
    use sw_api_types::{ActorKind, SessionTime, TimeRange};
    use sw_view_api::ViewError;
    use ww_si::{Millis, Nanos};

    const PERSON: Mover = Mover { actor: ActorId(1), kind: ActorKind::Person };
    const AGENT: Mover = Mover { actor: ActorId(2), kind: ActorKind::Agent };
    const RUN: Mover = Mover { actor: ActorId(3), kind: ActorKind::Tool };
    const NEXT_RUN: Mover = Mover { actor: ActorId(4), kind: ActorKind::Tool };

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn text(text: &str) -> MaxLen<String, CAPTION_MAX> {
        MaxLen::new(text.to_owned()).expect("a short text")
    }

    /// What the strip shows, and whether it waits for Next.
    fn strip(view: &View) -> Option<(String, bool)> {
        view.caption().map(|caption| (caption.text.to_string(), caption.waits))
    }

    fn course(asked_by: Option<ActorId>) -> PlayCourse {
        PlayCourse {
            at: at(100),
            when: at(0),
            speed: 2,
            looped: None,
            until: Some(at(500)),
            asked_by,
        }
    }

    /// A view that `asked_by` plays, whose run [RUN] waits for Next.
    fn waiting(asked_by: Option<ActorId>) -> (View, WaitNumber) {
        let mut view = View::default();
        view.told(&PlayTold::Playing(course(asked_by)));
        view.lead(RUN.actor).expect("room");
        let number = view.wait(RUN, text("Look"), at(0)).expect("play started it").expect("nobody waits");
        (view, number)
    }

    fn poll(view: &mut View, number: WaitNumber) -> Poll<bool> {
        view.poll_wait(number, &Context::from_waker(Waker::noop()))
    }

    #[test]
    fn the_hand_wins_until_play_starts_the_next_script() {
        let mut view = View::default();
        assert!(!view.take_over(), "no script moves the view");
        view.follow(AGENT.actor, true).expect("room");
        view.lead(RUN.actor).expect("room");
        view.set_cursor(RUN, Cursor::A, Some(at(1))).expect("play started it");

        assert!(view.take_over());
        assert!(!view.take_over(), "said once");
        assert_eq!(view.set_cursor(RUN, Cursor::A, Some(at(2))), Err(ViewError::NotFollowed));
        assert_eq!(view.say(RUN, text("Look")), Err(ViewError::NotFollowed));
        view.set_cursor(AGENT, Cursor::A, Some(at(3))).expect("the person follows it still");
        assert!(view.is_led(RUN.actor), "it is a script of play still");

        view.lead(NEXT_RUN.actor).expect("room");
        view.set_cursor(NEXT_RUN, Cursor::A, Some(at(4))).expect("the next one moves the view");
        view.set_cursor(RUN, Cursor::A, Some(at(5))).expect("the hand counts up to the next one");
    }

    #[test]
    fn what_play_does_is_no_hand_and_a_glide_of_the_person_is() {
        let mut view = View::default();
        view.lead(RUN.actor).expect("room");
        for ask in [PlayAsk::Pause, PlayAsk::Next, PlayAsk::Stretch] {
            view.ask_play(PERSON, ask, at(0)).expect("the person's");
        }
        // the timeline says so once it rests, also where a script took it
        view.show(PERSON, TimeRange { start: at(0), end: at(10) }, None).expect("the person's");
        assert!(view.is_toured());
        let to = TimeRange { start: at(0), end: at(5) };
        view.ask_play(PERSON, PlayAsk::Glide { to, during: Millis::new(0) }, at(0)).expect("the person's");
        assert!(!view.is_toured());
    }

    #[test]
    fn a_caption_is_the_last_one_set_and_goes_with_its_actor() {
        let mut view = View::default();
        assert_eq!(view.say(RUN, text("no")), Err(ViewError::NotFollowed), "play did not start it");
        view.say(PERSON, text("mine")).expect("a person may");
        view.lead(RUN.actor).expect("room");
        view.say(RUN, text("the run's")).expect("play started it");
        assert_eq!(strip(&view), Some(("the run's".to_owned(), false)));
        assert!(!view.keep_present(&[PERSON.actor, RUN.actor]), "both are here");
        assert!(view.keep_present(&[PERSON.actor]));
        assert_eq!(strip(&view), None, "a script that failed leaves none");

        view.say(PERSON, text("mine")).expect("a person may");
        view.say(PERSON, text(" ")).expect("a person may");
        assert_eq!(strip(&view), None, "an empty one takes it away");
    }

    #[test]
    fn next_goes_on_with_the_play_of_whoever_played() {
        let (mut view, number) = waiting(Some(AGENT.actor));
        assert_eq!(strip(&view), Some(("Look".to_owned(), true)));
        assert_eq!(view.wait(PERSON, text("two"), at(0)), Ok(None), "one waits already");
        let pause = view.take_play(at(0)).map(|asked| asked.ask);
        assert_eq!(pause, Some(PlayAsk::Pause));
        view.told(&PlayTold::Paused);
        assert_eq!(poll(&mut view, number), Poll::Pending);

        assert!(view.press_next(at(9)));
        assert_eq!(poll(&mut view, number), Poll::Ready(true));
        assert_eq!(strip(&view), None);
        let ask = PlayAsk::Play { from: None, to: Some(at(500)), speed: 2 };
        assert_eq!(view.take_play(at(9)), Some(Asked { ask, by: Some(AGENT.actor) }), "an agent's stays an agent's");
        assert!(!view.press_next(at(9)), "nobody waits");
    }

    #[test]
    fn next_starts_no_second_play() {
        // the person plays already
        let (mut view, _) = waiting(None);
        view.take_play(at(0)).expect("the pause");
        view.told(&PlayTold::Paused);
        view.told(&PlayTold::Playing(course(None)));
        assert!(view.press_next(at(1)));
        assert_eq!(view.take_play(at(1)), None);

        // the pause was not taken yet
        let (mut view, _) = waiting(None);
        assert!(view.press_next(at(1)));
        assert_eq!(view.take_play(at(1)), None, "it never paused");

        // it came to its end by itself
        let (mut view, _) = waiting(None);
        view.told(&PlayTold::Paused);
        view.take_play(at(0)).expect("the pause, too late");
        assert!(view.press_next(at(1)));
        assert_eq!(view.take_play(at(1)), None);

        // nothing played
        let mut view = View::default();
        view.wait(PERSON, text("Look"), at(0)).expect("a person may").expect("nobody waits");
        assert_eq!(view.take_play(at(0)), None);
        assert!(view.press_next(at(1)));
        assert_eq!(view.take_play(at(1)), None);
    }

    #[test]
    fn after_a_jump_past_its_end_play_goes_on_without_one() {
        let (mut view, _) = waiting(None);
        view.take_play(at(0)).expect("the pause");
        view.told(&PlayTold::Paused);
        view.set_cursor(PERSON, Cursor::Playhead, Some(at(700))).expect("the person's");
        view.press_next(at(1));
        let ask = PlayAsk::Play { from: None, to: None, speed: 2 };
        assert_eq!(view.take_play(at(1)), Some(Asked { ask, by: None }));
    }

    #[test]
    fn a_wait_ends_with_its_actor_or_its_call() {
        let (mut view, number) = waiting(None);
        assert!(view.keep_present(&[PERSON.actor]), "the run was stopped");
        assert_eq!((poll(&mut view, number), strip(&view)), (Poll::Ready(false), None));

        let (mut view, number) = waiting(None);
        assert!(view.end_wait(number));
        assert!(!view.end_wait(number), "it is over");
        let again = view.wait(RUN, text("two"), at(1)).expect("play started it").expect("nobody waits");
        assert!(!view.end_wait(number), "another's stays");
        assert_eq!(poll(&mut view, again), Poll::Pending);
    }
}
