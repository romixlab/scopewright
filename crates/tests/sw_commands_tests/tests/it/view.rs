//! The shared view through the gate: the person moves it, an agent reads it and points, and moves it only while
//! the person follows it.

use crate::{AGENT, Bench};
use futures_lite::StreamExt;
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, CursorId, MarkerKind, RunId, SessionTime, TRACKS_SHOWN_MAX, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_commands::{PlayAsk, PlayheadPut, SoundsChosen};
use sw_session_api::{History as _, Project as _, Session as _};
use sw_view_api::{StretchJump, View as _, ViewError, ViewMove};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

#[tokio::test(start_paused = true)]
async fn the_person_moves_the_view_and_the_agent_sees_it() {
    let bench = Bench::new();
    let view = bench.served.view();
    view.set_cursor(&Bench::person(), CursorId::A, Some(at(1_000)))
        .await
        .expect("the person moves the cursor");
    let range = TimeRange::new(at(0), at(5_000)).expect("a range");
    view.show(&Bench::person(), range, None).await.expect("the person shows a range");

    let seen = view.get(&Bench::agent()).await.expect("the agent reads the view");
    assert_eq!(seen.cursors.a, Some(at(1_000)));
    assert_eq!(seen.visible.range, range);
}

/// A move without a timeline that takes it answered as one that shows, so an agent took it for done.
#[tokio::test(start_paused = true)]
async fn a_move_says_why_nothing_goes_there() {
    let bench = Bench::new();
    let (view, person, agent) = (bench.served.view(), Bench::person(), Bench::agent());
    let range = TimeRange::new(at(0), at(5_000)).expect("a range");
    view.follow(&person, Bench::agent_id(), true).await.expect("the agent is there");
    let glide = Millis::new(100);
    assert_eq!(view.show(&agent, range, None).await.expect("followed"), ViewMove::NoTimeline);
    assert_eq!(view.glide(&agent, range, glide).await.expect("followed"), ViewMove::NoTimeline);
    assert_eq!(view.get(&agent).await.expect("readable").visible.range, range, "the view keeps it");

    let led = bench.commands.lead_view();
    assert_eq!(view.show(&agent, range, None).await.expect("followed"), ViewMove::Goes);
    assert_eq!(view.glide(&agent, range, glide).await.expect("followed"), ViewMove::Goes);
    drop(led);

    // the first holds something, so it stays open
    let (name, moment) = (MaxLen::new("in A".to_owned()).expect("short"), TargetOwned::Time(at(5)));
    view.mark(&person, moment, name, MarkerKind::Note).await.expect("put");
    let name = MaxLen::new("bench B".to_owned()).expect("short");
    bench.served.session().new(&person, name).await.expect("room for one more");
    assert_eq!(view.show(&agent, range, None).await.expect("followed"), ViewMove::OtherInFront);
}

#[tokio::test(start_paused = true)]
async fn an_agent_moves_the_view_only_while_followed() {
    let bench = Bench::new();
    let moved = bench.served.view().set_cursor(&Bench::agent(), CursorId::Playhead, Some(at(7))).await;
    assert!(matches!(moved, Err(CallError::Api(ViewError::NotFollowed))), "{moved:?}");
    let seen = bench.served.view().get(&Bench::person()).await.expect("readable");
    assert_eq!(seen.cursors.playhead, None, "a refused move changes nothing");
}

#[tokio::test(start_paused = true)]
async fn the_person_alone_chooses_whom_the_view_follows() {
    let bench = Bench::new();
    let view = bench.served.view();
    let (person, agent) = (Bench::person(), Bench::agent());
    let Ok(((), mut presence)) = view.presence(&person).await.expect("the stream opens") else {
        panic!("the presence stream opens")
    };
    presence.next().await.expect("the presence now").expect("an item");
    let itself = view.follow(&agent, Bench::agent_id(), true).await;
    assert!(matches!(itself, Err(CallError::Denied(_))), "an agent does not switch it on: {itself:?}");
    let nobody = view.follow(&person, ActorId(9), true).await;
    assert!(matches!(nobody, Err(CallError::Common(_))), "no such actor: {nobody:?}");

    view.follow(&person, Bench::agent_id(), true).await.expect("the person follows the agent");
    let now = presence.next().await.expect("the presence again").expect("an item");
    let followed: Vec<_> = now.actors.iter().filter(|entry| entry.followed).map(|entry| entry.actor).collect();
    assert_eq!(followed, [Bench::agent_id()], "every follower of the presence sees it");
    view.set_cursor(&agent, CursorId::Playhead, Some(at(7))).await.expect("the agent moves the view");

    view.follow(&person, Bench::agent_id(), false).await.expect("no longer");
    let moved = view.set_cursor(&agent, CursorId::Playhead, Some(at(8))).await;
    assert!(matches!(moved, Err(CallError::Api(ViewError::NotFollowed))), "{moved:?}");
    let seen = view.get(&person).await.expect("readable");
    assert_eq!(seen.cursors.playhead, Some(at(7)), "the one move while it was followed");
}

/// Whom the person follows, and whether that is paused, as an agent reads it.
async fn following(bench: &Bench) -> Option<(ActorId, bool)> {
    let now = bench.served.view().following(&Bench::agent()).await.expect("readable");
    now.map(|now| (now.actor, now.is_paused))
}

#[tokio::test(start_paused = true)]
async fn the_hand_of_the_person_pauses_following_until_they_go_on() {
    let bench = Bench::new();
    let (view, person, agent) = (bench.served.view(), Bench::person(), Bench::agent());
    let range = TimeRange::new(at(0), at(5_000)).expect("a range");
    assert_eq!(following(&bench).await, None, "off at first");
    for how in ["told", "a jump", "a glide", "a hand on the view"] {
        view.follow(&person, Bench::agent_id(), true).await.expect("the agent is there");
        view.set_cursor(&agent, CursorId::Playhead, Some(at(7))).await.expect("followed");
        assert_eq!(bench.commands.take_playhead(), Some(PlayheadPut(Some(at(7)))), "the timeline goes there");
        match how {
            "told" => view.pause_follow(&person).await,
            "a jump" => view.jump_stretch(&person, StretchJump::Start).await,
            "a glide" => view.glide(&person, range, Millis::new(0)).await.map(drop),
            _ => view.take_over(&person).await,
        }
        .expect("the person's");
        assert_eq!(following(&bench).await, Some((Bench::agent_id(), true)), "{how}");
        let moved = view.set_cursor(&agent, CursorId::Playhead, Some(at(8))).await;
        assert!(matches!(moved, Err(CallError::Api(ViewError::NotFollowed))), "{how}: {moved:?}");
    }
    let text = ViewError::NotFollowed.to_string();
    assert!(text.contains("\"Follow\"") && text.contains("Edit, Agents"), "it says where the switch is: {text}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_neither_pauses_nor_switches_following() {
    let bench = Bench::new();
    let (view, person, agent) = (bench.served.view(), Bench::person(), Bench::agent());
    let refused = view.pause_follow(&agent).await;
    assert!(matches!(refused, Err(CallError::Denied(_))), "{refused:?}");
    view.follow(&person, Bench::agent_id(), true).await.expect("the agent is there");
    view.pause_follow(&person).await.expect("the person's");
    let itself = view.follow(&agent, Bench::agent_id(), true).await;
    assert!(matches!(itself, Err(CallError::Denied(_))), "it does not go on by itself: {itself:?}");
    assert_eq!(following(&bench).await, Some((Bench::agent_id(), true)));
    let a_person = view.follow(&person, Bench::person_id(), true).await;
    assert!(matches!(a_person, Err(CallError::Common(_))), "a person needs no switch: {a_person:?}");
}

#[tokio::test(start_paused = true)]
async fn following_ends_as_the_agent_leaves() {
    let bench = Bench::new();
    let (view, person) = (bench.served.view(), Bench::person());
    view.follow(&person, Bench::agent_id(), true).await.expect("the agent is there");
    assert_eq!(bench.commands.following().map(|(_, name)| name), Some("claude-code#1".to_owned()));
    bench.commands.actors().leave(AGENT);
    let now = view.following(&person).await.expect("readable");
    assert_eq!(now, None, "its connection closed");
    assert_eq!(bench.commands.following(), None);
}

#[tokio::test(start_paused = true)]
async fn an_agents_pointer_reaches_the_presence_stream() {
    let bench = Bench::new();
    let view = bench.served.view();
    let Ok(((), mut presence)) = view.presence(&Bench::person()).await.expect("the stream opens") else {
        panic!("the presence stream opens")
    };
    let first = presence.next().await.expect("the presence now").expect("an item");
    let actors: Vec<_> = first.actors.iter().map(|entry| entry.actor).collect();
    assert_eq!(actors, vec![Bench::person_id()], "the person is present from the start");

    view.point(&Bench::agent(), Some(TargetOwned::Time(at(42))), None).await.expect("the agent points");
    let next = presence.next().await.expect("the presence again").expect("an item");
    let agent = next.actors.iter().find(|entry| entry.actor == Bench::agent_id()).expect("the agent is present");
    assert_eq!(agent.pointer, Some(TargetOwned::Time(at(42))));
}

/// Tracks of one run.
fn tracks(ids: &[u64]) -> MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX> {
    let run = RunId { record: [1; 16], nonce: 1 };
    MaxLen::new(ids.iter().map(|id| TrackRef { run, track: TrackId(*id) }).collect()).expect("few tracks")
}

/// FILE-19: the tracks muted and soloed are the person's choice, or a followed agent's, each list whole each time.
#[tokio::test(start_paused = true)]
async fn the_tracks_muted_and_soloed_are_set_whole() {
    let bench = Bench::new();
    let view = bench.served.view();
    let (person, agent) = (Bench::person(), Bench::agent());
    for refused in [view.silence(&agent, tracks(&[1])).await, view.solo(&agent, tracks(&[1])).await] {
        assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    }
    assert_eq!(bench.commands.sounds_chosen(), SoundsChosen::default(), "a refused call changes nothing");

    view.silence(&person, tracks(&[1, 2])).await.expect("set");
    view.silence(&person, tracks(&[2])).await.expect("set");
    view.solo(&person, tracks(&[2, 3])).await.expect("set");
    assert_eq!(view.silenced(&agent).await.expect("readable"), tracks(&[2]), "in place of those before");
    assert_eq!(view.soloed(&agent).await.expect("readable"), tracks(&[2, 3]), "a track may be both");
    let chosen = SoundsChosen { muted: tracks(&[2]), soloed: tracks(&[2, 3]) };
    assert_eq!(bench.commands.sounds_chosen(), chosen, "as the timeline reads it");

    view.follow(&person, Bench::agent_id(), true).await.expect("the person follows the agent");
    view.solo(&agent, tracks(&[])).await.expect("a followed agent chooses too");
    view.silence(&person, tracks(&[])).await.expect("set");
    assert_eq!(bench.commands.sounds_chosen(), SoundsChosen::default(), "every track sounds again");
}

/// FILE-19: the project keeps the choice, which is neither an unsaved change nor a step to undo.
#[tokio::test(start_paused = true)]
async fn the_project_keeps_the_tracks_muted_and_soloed() {
    let bench = Bench::on_files();
    let (session, view, person) = (bench.served.session(), bench.served.view(), Bench::person());
    let file = bench.root.path().join("choice.wwt");
    session.project().save_as(&person, crate::project::at(&file)).await.expect("saved");
    view.silence(&person, tracks(&[3])).await.expect("set");
    assert!(!session.current(&person).await.expect("readable").unsaved, "nothing to save");

    view.mark(&person, TargetOwned::Time(at(5)), MaxLen::new("go".to_owned()).expect("short"), MarkerKind::Flag)
        .await
        .expect("an entry to undo");
    view.silence(&person, tracks(&[1])).await.expect("set");
    view.solo(&person, tracks(&[2])).await.expect("set");
    session.history().undo(&person).await.expect("the marker is taken back");
    session.history().undo(&person).await.expect_err("the choice made before it is no step");
    let chosen = SoundsChosen { muted: tracks(&[1]), soloed: tracks(&[2]) };
    assert_eq!(bench.commands.sounds_chosen(), chosen, "an undo takes back the marker, not the choice");

    session.project().save(&person).await.expect("saved");
    session.project().close(&person).await.expect("nothing to save");
    assert_eq!(bench.commands.sounds_chosen(), SoundsChosen::default(), "a new project has none");
    session.open(&person, crate::project::at(&file)).await.expect("opens");
    assert_eq!(bench.commands.sounds_chosen(), chosen, "it opens as it was left");
}

/// What the timeline was asked, whoever asked.
fn asked_to_play(bench: &Bench) -> Option<PlayAsk> {
    bench.commands.take_play().map(|asked| asked.ask)
}

/// TL-356: a play or a jump by recordings waits for the timeline, once; an agent's only while the person follows it.
#[tokio::test(start_paused = true)]
async fn a_play_by_recordings_reaches_the_timeline_once() {
    let bench = Bench::new();
    let view = bench.served.view();
    let refused = view.play_stretch(&Bench::agent()).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    assert_eq!(asked_to_play(&bench), None, "a refused play asks nothing");

    view.play_stretch(&Bench::person()).await.expect("asked");
    assert_eq!(asked_to_play(&bench), Some(PlayAsk::Stretch));
    assert_eq!(asked_to_play(&bench), None, "taken once");
    for (to, asked) in [
        (StretchJump::Next, PlayAsk::Next),
        (StretchJump::PreviousOnAnyLane, PlayAsk::PreviousOnAnyLane),
        (StretchJump::NextOnAnyLane, PlayAsk::NextOnAnyLane),
    ] {
        view.jump_stretch(&Bench::person(), to).await.expect("asked");
        assert_eq!(asked_to_play(&bench), Some(asked));
    }
}
