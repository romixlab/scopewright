//! The shared view: what the person sees, and where each actor points.
//!
//! The selection, the cursors and the visible range are the person's. An agent or a tool moves them only while the
//! person follows it (Q7); its own pointer it sets at any time. View state is transient: never logged, undone or
//! saved, except the layout's view settings.

use std::collections::BTreeMap;
use sw_api_types::{
    ActorId, ActorKind, CursorId, Cursors, LAYOUT_NAME_MAX, SelectionOwned, SessionTime, TRACKS_SHOWN_MAX, TargetOwned, TimeRange,
    TrackRef, ViewStateOwned, VisibleRangeOwned, WidgetRefOwned,
};
use sw_view_api::{ActivityOwned, NOTE_MAX, PRESENCE_MAX, PresenceEntryOwned, PresenceOwned, ViewError};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// Who moves the view: the actor and its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mover {
    /// The actor.
    pub actor: ActorId,
    /// What it is: a person moves the view at any time.
    pub kind: ActorKind,
}

/// A cursor of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// The playhead.
    Playhead,
    /// Cursor A of a measurement.
    A,
    /// Cursor B of a measurement.
    B,
}

impl Cursor {
    /// The cursor `id` names; `None` for one this build does not know.
    pub fn of(id: CursorId) -> Option<Self> {
        match id {
            CursorId::Playhead => Some(Self::Playhead),
            CursorId::A => Some(Self::A),
            CursorId::B => Some(Self::B),
            CursorId::Unknown(_) => None,
        }
    }
}

/// Where an actor points, with its note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointer {
    /// What it points at.
    pub target: TargetOwned,
    /// What it says about it.
    pub note: Option<MaxLen<String, NOTE_MAX>>,
}

/// One actor's presence: its pointer and what it does.
#[derive(Clone, Debug)]
struct Present {
    pointer: Option<Pointer>,
    activity: ActivityOwned,
    /// The person's view takes its moves.
    followed: bool,
}

impl Default for Present {
    fn default() -> Self {
        Self { pointer: None, activity: ActivityOwned::Idle, followed: false }
    }
}

/// What a command asks of the session's timeline, which alone knows where its recordings start and end (TL-356).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayAsk {
    /// Play to the end of the recording under the playhead, or of the next one; pause while it does.
    Stretch,
    /// Put the playhead at the nearest start or end of a recording before it.
    Previous,
    /// Put the playhead at the nearest start or end of a recording after it.
    Next,
    /// Put the playhead at the session's start.
    Start,
    /// Put the playhead at the nearest start or end of any one lane's recording before it.
    PreviousOnAnyLane,
    /// Put the playhead at the nearest start or end of any one lane's recording after it.
    NextOnAnyLane,
    /// Play from a place, else from the playhead, at a speed in times real time, negative backwards, to a place.
    Play {
        /// Where it starts; `None` at the playhead.
        from: Option<SessionTime>,
        /// Where it pauses.
        to: Option<SessionTime>,
        /// How fast.
        speed: i8,
    },
    /// Pause.
    Pause,
    /// Move and zoom to a range within a time.
    Glide {
        /// The range shown at the end.
        to: TimeRange,
        /// How long it takes.
        during: Millis<u32>,
    },
}

/// What was asked of the timeline, and by whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    /// What.
    pub ask: PlayAsk,
    /// The agent or script that asked; `None` for a person.
    pub by: Option<ActorId>,
}

/// How long an ask waits for a timeline to take it: one opened later does not start to play on its own.
const PLAY_ASK_WAIT: Nanos<i64> = Nanos::new(1_000_000_000);

/// The view of one session.
#[derive(Debug)]
pub struct View {
    state: ViewStateOwned,
    /// Each actor's pointer and activity, and whether the person follows it, at most [PRESENCE_MAX].
    present: BTreeMap<ActorId, Present>,
    /// The person's actor, whose presence looks at the visible range.
    person: Option<ActorId>,
    /// The last [PlayAsk] and when it came, until a timeline takes it.
    play: Option<(Asked, SessionTime)>,
    /// The tracks whose sound the timeline leaves out as it plays.
    silenced: MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>,
}

impl Default for View {
    fn default() -> Self {
        let zero = SessionTime::new(Nanos::new(0));
        let state = ViewStateOwned {
            selection: SelectionOwned { items: empty(), range: None, tracks: empty() },
            cursors: Cursors { playhead: None, a: None, b: None },
            visible: VisibleRangeOwned { range: TimeRange { start: zero, end: zero }, tracks: empty() },
            layout: None,
            focus: None,
        };
        Self {
            state,
            present: BTreeMap::new(),
            person: None,
            play: None,
            silenced: empty(),
        }
    }
}

impl View {
    /// The view as the person sees it.
    pub fn get(&self) -> &ViewStateOwned {
        &self.state
    }

    /// Selects `selection`.
    ///
    /// # Errors
    ///
    /// [ViewError::NotFollowed] for an agent or a tool the person does not follow.
    pub fn select(&mut self, by: Mover, selection: SelectionOwned) -> Result<(), ViewError> {
        self.may_move(by)?;
        self.state.selection = selection;
        Ok(())
    }

    /// Sets `cursor` to `at`, or clears it.
    ///
    /// # Errors
    ///
    /// [ViewError::NotFollowed] for an agent or a tool the person does not follow.
    pub fn set_cursor(&mut self, by: Mover, cursor: Cursor, at: Option<SessionTime>) -> Result<(), ViewError> {
        self.may_move(by)?;
        let cursors = &mut self.state.cursors;
        match cursor {
            Cursor::Playhead => cursors.playhead = at,
            Cursor::A => cursors.a = at,
            Cursor::B => cursors.b = at,
        }
        Ok(())
    }

    /// Asks `ask` of the session's timeline at `now`; the last ask counts.
    ///
    /// # Errors
    ///
    /// [ViewError::NotFollowed] for an agent or a tool the person does not follow.
    pub fn ask_play(&mut self, by: Mover, ask: PlayAsk, now: SessionTime) -> Result<(), ViewError> {
        self.may_move(by)?;
        let by = (by.kind != ActorKind::Person).then_some(by.actor);
        self.play = Some((Asked { ask, by }, now));
        Ok(())
    }

    /// What was asked of the session's timeline just before `now`, once.
    pub fn take_play(&mut self, now: SessionTime) -> Option<Asked> {
        let (asked, at) = self.play.take()?;
        (now.raw().saturating_sub(at.raw()) <= PLAY_ASK_WAIT.get()).then_some(asked)
    }

    /// Leaves the sound of `tracks` out as the timeline plays, in place of those left out before; whether that changed
    /// anything.
    ///
    /// # Errors
    ///
    /// [ViewError::NotFollowed] for an agent or a tool the person does not follow.
    pub fn silence(&mut self, by: Mover, tracks: MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>) -> Result<bool, ViewError> {
        self.may_move(by)?;
        let is_new = self.silenced != tracks;
        self.silenced = tracks;
        Ok(is_new)
    }

    /// The tracks whose sound the timeline leaves out as it plays.
    pub const fn silenced(&self) -> &MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX> {
        &self.silenced
    }

    /// Shows `range`, and `tracks` top to bottom when given.
    ///
    /// # Errors
    ///
    /// [ViewError::NotFollowed] for an agent or a tool the person does not follow.
    pub fn show(&mut self, by: Mover, range: TimeRange, tracks: Option<Vec<TrackRef>>) -> Result<(), ViewError> {
        self.may_move(by)?;
        self.state.visible.range = range;
        if let Some(tracks) = tracks {
            self.state.visible.tracks = MaxLen::new(tracks).map_err(|_| too_many(TRACKS_SHOWN_MAX))?;
        }
        Ok(())
    }

    /// Names the layout the view is in; `None` when none is loaded.
    pub fn set_layout(&mut self, name: Option<MaxLen<String, LAYOUT_NAME_MAX>>) {
        self.state.layout = name;
    }

    /// Gives the keyboard focus to `widget`, or to none.
    pub fn set_focus(&mut self, widget: Option<WidgetRefOwned>) {
        self.state.focus = widget;
    }

    /// Takes the moves of `actor` into the person's view, or stops taking them. One followed is present.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when [PRESENCE_MAX] other actors are present.
    pub fn follow(&mut self, actor: ActorId, on: bool) -> Result<(), ViewError> {
        if on {
            self.present_mut(actor)?.followed = true;
        } else if let Some(present) = self.present.get_mut(&actor) {
            present.followed = false;
        }
        Ok(())
    }

    /// Whether the person follows `actor`.
    pub(crate) fn follows(&self, actor: ActorId) -> bool {
        self.present.get(&actor).is_some_and(|present| present.followed)
    }

    /// Sets the pointer of `actor`, or takes it away.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when [PRESENCE_MAX] other actors are present.
    pub fn point(&mut self, actor: ActorId, pointer: Option<Pointer>) -> Result<(), ViewError> {
        self.present_mut(actor)?.pointer = pointer;
        Ok(())
    }

    /// Where `actor` points.
    pub fn pointer(&self, actor: ActorId) -> Option<&Pointer> {
        self.present.get(&actor).and_then(|present| present.pointer.as_ref())
    }

    /// Sets what `actor` does: idle, reading, waiting for an approval, running a command.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when [PRESENCE_MAX] other actors are present.
    pub fn set_activity(&mut self, actor: ActorId, activity: ActivityOwned) -> Result<(), ViewError> {
        if activity == ActivityOwned::Idle && !self.present.contains_key(&actor) {
            return Ok(()); // the last call of one that left ends after it
        }
        self.present_mut(actor)?.activity = activity;
        Ok(())
    }

    /// Names the person, present from now on and looking at the visible range.
    pub fn set_person(&mut self, person: ActorId) {
        self.person = Some(person);
        self.present.entry(person).or_default();
    }

    /// Takes the actors that are not `connected` out of the view: their pointer, their activity and the person's follow.
    /// Whether one was in it.
    pub fn keep_present(&mut self, connected: &[ActorId]) -> bool {
        let before = self.present.len();
        self.present.retain(|actor, _| connected.contains(actor));
        self.present.len() != before
    }

    /// Every present actor: its pointer, what it looks at and what it does.
    pub fn presence(&self) -> PresenceOwned {
        let entries = self.present.iter().take(PRESENCE_MAX).map(|(actor, present)| PresenceEntryOwned {
            actor: *actor,
            pointer: present.pointer.as_ref().map(|pointer| pointer.target.clone()),
            looking_at: (self.person == Some(*actor)).then_some(self.state.visible.range),
            activity: present.activity.clone(),
            followed: present.followed,
        });
        PresenceOwned {
            actors: MaxLen::new(entries.collect()).expect("taken up to PRESENCE_MAX"),
        }
    }

    fn may_move(&self, by: Mover) -> Result<(), ViewError> {
        if by.kind == ActorKind::Person || self.follows(by.actor) {
            Ok(())
        } else {
            Err(ViewError::NotFollowed)
        }
    }

    fn present_mut(&mut self, actor: ActorId) -> Result<&mut Present, ViewError> {
        if !self.present.contains_key(&actor) && self.present.len() >= PRESENCE_MAX {
            return Err(too_many(PRESENCE_MAX));
        }
        Ok(self.present.entry(actor).or_default())
    }
}

fn empty<T, const MAX: usize>() -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(Vec::new()).expect("an empty list fits")
}

fn too_many(max: usize) -> ViewError {
    let max = u32::try_from(max).expect("a view limit fits u32");
    ViewError::Limit { limit: sw_api_types::LimitError::TooMany { max } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSON: Mover = Mover { actor: ActorId(1), kind: ActorKind::Person };
    const AGENT: Mover = Mover { actor: ActorId(2), kind: ActorKind::Agent };

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    #[test]
    fn the_person_moves_the_view() {
        let mut view = View::default();
        view.set_cursor(PERSON, Cursor::A, Some(at(5))).expect("a person moves the view");
        view.show(PERSON, TimeRange { start: at(0), end: at(10) }, None).expect("a person moves the view");
        assert_eq!(view.get().cursors.a, Some(at(5)));
        assert_eq!(view.get().visible.range.end, at(10));
    }

    #[test]
    fn an_agent_moves_the_view_only_while_followed() {
        let mut view = View::default();
        assert_eq!(view.set_cursor(AGENT, Cursor::Playhead, Some(at(1))), Err(ViewError::NotFollowed));
        assert_eq!(view.get().cursors.playhead, None, "a refused move changes nothing");
        view.follow(AGENT.actor, true).expect("room for one");
        view.set_cursor(AGENT, Cursor::Playhead, Some(at(1))).expect("followed");
        view.follow(AGENT.actor, false).expect("room for one");
        let selection = SelectionOwned { items: empty(), range: None, tracks: empty() };
        assert_eq!(view.select(AGENT, selection), Err(ViewError::NotFollowed));
    }

    #[test]
    fn an_agent_points_without_being_followed() {
        let mut view = View::default();
        view.set_person(PERSON.actor);
        let pointer = Pointer { target: TargetOwned::Time(at(7)), note: None };
        view.point(AGENT.actor, Some(pointer.clone())).expect("room");
        let presence = view.presence();
        let entries: Vec<_> = presence.actors.iter().map(|entry| (entry.actor, entry.pointer.clone(), entry.looking_at)).collect();
        let visible = view.get().visible.range;
        assert_eq!(entries, vec![(PERSON.actor, None, Some(visible)), (AGENT.actor, Some(pointer.target), None)]);
        assert!(!view.keep_present(&[PERSON.actor, AGENT.actor]), "both are here");
        assert!(view.keep_present(&[PERSON.actor]), "the agent left");
        view.set_activity(AGENT.actor, ActivityOwned::Idle).expect("nothing to note");
        assert_eq!(view.presence().actors.len(), 1);
    }

    #[test]
    fn presence_holds_at_most_its_limit() {
        let mut view = View::default();
        for actor in 0..PRESENCE_MAX as u64 {
            view.set_activity(ActorId(actor), ActivityOwned::Reading).expect("room");
        }
        let one_more = view.set_activity(ActorId(PRESENCE_MAX as u64), ActivityOwned::Reading);
        assert!(matches!(one_more, Err(ViewError::Limit { .. })));
        view.set_activity(ActorId(0), ActivityOwned::Reading).expect("a present actor stays");
    }
}
