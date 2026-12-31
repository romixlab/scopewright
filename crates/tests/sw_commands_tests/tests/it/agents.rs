//! An agent in a tile through the gate (AI-27, AI-28, AI-29): the project and the place it acts on, its links, and what
//! the person hands it.

use crate::session::{cycle, name, refused};
use crate::{AGENT, Bench, TokioTasks};
use std::sync::{Arc, Mutex};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    EntryRef, ItemRef, LookupError, MarkerKind, RoleOwned, SessionId, SessionTime, SourceRefOwned, TargetOwned, TimeRange, TrackId,
    TrackRef, WidgetRefOwned, WidgetSourceOwned,
};
use sw_commands::{Anchor, Commands, HandOver, HandOverError, Placement, Reveal, SESSION};
use sw_layouts_api::{Layouts as _, WidgetPlace};
use sw_session_api::{History as _, Project as _, Session as _, Threads as _};
use sw_session_host::{HeldTasks, Tasks};
use sw_view_api::{LinkId, View as _, ViewError};
use wire_weaver::CallContext;
use wire_weaver::ConnectionId;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A program that keeps the lines it is told.
#[derive(Default)]
pub(crate) struct Told(Mutex<Vec<String>>);

impl Program for Told {
    fn end(&self) {}

    fn paste(&self, line: &str) -> Result<(), TellError> {
        self.0.lock().expect("no test panicked").push(line.to_owned());
        Ok(())
    }
}

pub(crate) const TILE: TileId = TileId(5);

/// Seats the bench's agent in [TILE], which runs `program`.
pub(crate) fn seated(bench: &Bench, program: Arc<Told>) -> Shown {
    let seat = Seat {
        tile: TILE,
        session: bench.commands.focused(),
        name: "Claude".to_owned(),
        preset: Preset::Claude,
        host: None,
    };
    let shown = bench.commands.agents().sit(seat.clone(), Token::new([1; 16])).expect("room");
    bench.commands.agents().started(TILE, program);
    bench.commands.take_seat(ConnectionId(AGENT.0), &seat).expect("its project is open");
    shown
}

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn at(nanos: i64) -> TargetOwned {
    TargetOwned::Time(SessionTime::new(Nanos::new(nanos)))
}

#[tokio::test(start_paused = true)]
async fn what_an_agent_opens_goes_beside_its_own_tile() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let layouts = bench.served.layouts();
    let opened = layouts
        .open_widget(&Bench::agent(), text("terminal"), None, None, None, None)
        .await
        .expect("a known kind")
        .widget;
    let beside = Placement {
        session: SESSION,
        place: WidgetPlace::Beside,
        at: Some(Anchor::Agent(TILE)),
        share: None,
    };
    assert_eq!(bench.commands.take_placement(&opened), Some(beside));
    assert_eq!(bench.commands.take_placement(&opened), None, "taken once");

    let place = Some(WidgetPlace::Below);
    let asked = layouts
        .open_widget(&Bench::agent(), text("terminal"), None, place, None, None)
        .await
        .expect("a known kind")
        .widget;
    let below = Placement {
        session: SESSION,
        place: WidgetPlace::Below,
        at: Some(Anchor::Agent(TILE)),
        share: None,
    };
    assert_eq!(bench.commands.take_placement(&asked), Some(below), "the side it asked for");

    let place = Some(WidgetPlace::Tab);
    let tabbed = layouts
        .open_widget(&Bench::agent(), text("terminal"), None, place, None, None)
        .await
        .expect("a known kind")
        .widget;
    let tab = Placement {
        session: SESSION,
        place: WidgetPlace::Tab,
        at: Some(Anchor::Agent(TILE)),
        share: None,
    };
    assert_eq!(bench.commands.take_placement(&tabbed), Some(tab), "a tab of its own tile");

    let own = layouts
        .open_widget(&Bench::person(), text("terminal"), None, None, None, None)
        .await
        .expect("a known kind")
        .widget;
    assert_eq!(bench.commands.take_placement(&own), None, "the person's goes to a tab as always");
}

#[tokio::test(start_paused = true)]
async fn an_open_widget_comes_to_the_front_on_request() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let widget = layouts
        .open_widget(&Bench::person(), text("terminal"), None, None, None, None)
        .await
        .expect("a known kind")
        .widget;
    layouts.reveal(&Bench::agent(), widget.clone()).await.expect("it is open");
    let session = bench.commands.focused();
    assert_eq!(bench.commands.take_reveals(), [Reveal { widget: widget.clone(), session }]);
    assert_eq!(bench.commands.take_reveals(), [], "taken once");
    let closed = WidgetRefOwned { instance: 9, ..widget };
    assert!(layouts.reveal(&Bench::agent(), closed).await.is_err(), "no such widget is open");
}

#[tokio::test(start_paused = true)]
async fn a_link_keeps_its_number_and_leads_to_its_target() {
    let bench = Bench::new();
    let view = bench.served.view();
    let cx = Bench::agent();
    assert_eq!(view.link(&cx, at(5), text("the dip")).await.expect("room").as_str(), "sw:1/the-dip");
    assert_eq!(view.link(&cx, at(9), text("the edge")).await.expect("room").as_str(), "sw:2/the-edge");
    assert_eq!(
        view.link(&cx, at(5), text("the drop")).await.expect("room").as_str(),
        "sw:1/the-drop",
        "the same target"
    );
    let linked = view.linked(&cx, LinkId(1)).await.expect("made");
    assert_eq!((linked.name.as_str(), linked.target, linked.is_gone), ("the drop", at(5), false));
    let unknown = view.linked(&cx, LinkId(3)).await.expect_err("never made");
    assert!(matches!(unknown, CallError::Api(ViewError::Lookup { .. })), "{unknown:?}");
    assert!(view.link(&cx, at(1), text(" ")).await.is_err(), "a name is not blank");
}

/// The person's VBUS cycle on the Who track: the one item of its lane.
async fn acted(bench: &Bench) -> ItemRef {
    let run = cycle(bench).await.run;
    let track = bench.commands.who_lane(Bench::person_id()).expect("the person acted");
    ItemRef { run, track, ordinal: 0 }
}

/// A source of the device of `role`.
fn source(role: &str) -> TargetOwned {
    TargetOwned::Source(SourceRefOwned { role: RoleOwned(text(role)), path: text("uart[0]") })
}

/// The lookup a view command was refused for.
fn lookup<T>(reply: Result<T, CallError<ViewError>>) -> Option<LookupError> {
    match refused(reply) {
        Some(ViewError::Lookup { lookup }) => Some(lookup),
        _ => None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_to_what_the_project_has_not_is_refused() {
    let bench = Bench::new();
    let view = bench.served.view();
    let cx = Bench::agent();
    let act = acted(&bench).await;
    let after = TargetOwned::Item(ItemRef { ordinal: 99, ..act });
    assert_eq!(lookup(view.link(&cx, after, text("no act")).await), Some(LookupError::UnknownItem));
    let track = TargetOwned::Track(TrackRef { run: act.run, track: TrackId(1) });
    assert_eq!(lookup(view.link(&cx, track, text("no lane")).await), Some(LookupError::UnknownTrack));
    let run = sw_api::sw_api_types::RunId { nonce: act.run.nonce.wrapping_add(1), ..act.run };
    let run = TargetOwned::Track(TrackRef { run, track: act.track });
    assert_eq!(lookup(view.link(&cx, run, text("no run")).await), Some(LookupError::UnknownTape));
    assert_eq!(lookup(view.link(&cx, source("pw7"), text("no device")).await), Some(LookupError::UnknownSource));
    let made = view.link(&cx, TargetOwned::Item(act), text("VBUS off")).await.expect("the act is there");
    assert_eq!(made.as_str(), "sw:1/VBUS-off", "a refused one took no number");
}

#[tokio::test(start_paused = true)]
async fn a_link_to_a_deleted_marker_is_gone_until_an_undo() {
    let bench = Bench::new();
    let (view, person) = (bench.served.view(), Bench::person());
    let mark = view.mark(&person, at(5_000_000), text("boot"), MarkerKind::Flag).await.expect("put");
    view.link(&person, TargetOwned::Entry(mark), text("boot")).await.expect("it is there");
    assert!(!view.linked(&person, LinkId(1)).await.expect("made").is_gone);

    let session = bench.served.session();
    let marks: MaxLen<Vec<EntryRef>, 64> = MaxLen::new(vec![mark]).expect("one");
    session.threads().delete_items(&person, marks).await.expect("deleted");
    assert!(view.linked(&person, LinkId(1)).await.expect("made").is_gone, "looked up anew");
    assert_eq!(lookup(view.show_link(&person, LinkId(1)).await), Some(LookupError::UnknownEntry));

    session.history().undo(&person).await.expect("the deletion is an entry");
    assert!(!view.linked(&person, LinkId(1)).await.expect("made").is_gone, "it is back");
}

/// A chip is painted each frame, and a look at an item of a finished run reads its file.
#[tokio::test(start_paused = true)]
async fn a_chip_painted_again_and_again_has_its_target_looked_up_once() {
    let tasks = Arc::new(HeldTasks::new(Commands::LINK_TASK, Arc::new(TokioTasks)));
    let bench = Bench::on_files_on(Arc::clone(&tasks) as Arc<dyn Tasks>);
    let (view, person) = (bench.served.view(), Bench::person());
    let mark = view.mark(&person, at(5_000_000), text("boot"), MarkerKind::Flag).await.expect("put");
    view.link(&person, TargetOwned::Entry(mark), text("boot")).await.expect("it is there");
    // what ten frames show, and how many looks they started; each is run after them
    let frames = async || {
        let paint = || bench.commands.link_card(bench.commands.focused(), LinkId(1)).expect("made");
        let first = paint();
        assert!((1..10).all(|_| paint() == first), "nothing changed between them");
        let mut looks = 0;
        while let Some(look) = tasks.take() {
            looks += 1;
            look.await;
        }
        (first, looks)
    };
    let (unknown, looks) = frames().await;
    assert_eq!((unknown.place, unknown.is_looking, looks), (None, true, 1), "the frames do not wait for the file");
    let (known, looks) = frames().await;
    let start = known.place.map(|(range, _)| range.start.raw());
    assert_eq!((start, known.is_looking, looks), (Some(5_000_000), false, 0));

    let marks: MaxLen<Vec<EntryRef>, 64> = MaxLen::new(vec![mark]).expect("one");
    bench.served.session().threads().delete_items(&person, marks).await.expect("deleted");
    assert_eq!(frames().await.1, 1, "the project changed");
    let (gone, looks) = frames().await;
    assert_eq!((gone.link.is_gone, gone.place, looks), (true, None, 0));
}

#[tokio::test(start_paused = true)]
async fn a_link_to_a_span_selects_it_and_shows_its_time_and_lane() {
    let bench = Bench::new();
    let (view, person) = (bench.served.view(), Bench::person());
    let act = acted(&bench).await;
    view.link(&Bench::agent(), TargetOwned::Item(act), text("VBUS off")).await.expect("it is there");
    view.show_link(&person, LinkId(1)).await.expect("shown");

    let lane = TrackRef { run: act.run, track: act.track };
    let shown = view.get(&person).await.expect("readable");
    assert_eq!(shown.selection.items.as_slice(), [act]);
    assert_eq!(shown.visible.tracks.as_slice(), [lane]);
    let (when, lanes) = bench.commands.target_place(bench.commands.focused(), &TargetOwned::Item(act)).expect("it is there");
    let (seen, when) = (shown.visible.range, (when.start, when.end));
    assert!(seen.start <= when.0 && when.1 <= seen.end, "{seen:?} holds {when:?}");
    assert_eq!(lanes.len(), 1, "the chip names the lane");
}

#[tokio::test(start_paused = true)]
async fn a_followed_link_moves_the_playhead_to_a_moment_and_waits_for_the_timeline_once() {
    let bench = Bench::new();
    let (view, person, session) = (bench.served.view(), Bench::person(), bench.commands.focused());
    let before = view.get(&person).await.expect("readable");
    let TargetOwned::Time(when) = at(5_000_000) else { panic!("a time") };
    view.link(&person, at(5_000_000), text("the dip")).await.expect("room");
    view.show_link(&person, LinkId(1)).await.expect("shown");
    let shown = view.get(&person).await.expect("readable");
    assert_eq!(shown.cursors.playhead, Some(when));
    assert_eq!(bench.commands.take_timeline_reveals(), [session], "the timeline comes to the front");
    assert_eq!(bench.commands.take_timeline_reveals(), [], "once");
    assert_eq!(bench.commands.take_followed(session, &before), None, "a view read before the click");
    let followed = bench.commands.take_followed(session, &shown).expect("it waits");
    assert_eq!((followed.target, followed.playhead), (at(5_000_000), Some(when)));
    assert_eq!(bench.commands.take_followed(session, &shown), None, "once");

    let start = SessionTime::new(Nanos::new(0));
    let stretch = TargetOwned::Range(TimeRange::new(start, when).expect("in order"));
    view.link(&person, stretch, text("the ramp")).await.expect("room");
    view.show_link(&person, LinkId(2)).await.expect("shown");
    let shown = view.get(&person).await.expect("readable");
    assert_eq!(shown.cursors.playhead, Some(when), "a stretch is no place for the playhead");
    let followed = bench.commands.take_followed(session, &shown).expect("it waits");
    assert_eq!(followed.playhead, None);
}

#[tokio::test(start_paused = true)]
async fn a_link_to_a_mark_shows_its_time_in_the_middle_of_the_view() {
    let bench = Bench::new();
    let (view, person) = (bench.served.view(), Bench::person());
    let mark = view.mark(&person, at(5_000_000), text("boot"), MarkerKind::Flag).await.expect("put");
    view.link(&person, TargetOwned::Entry(mark), text("boot")).await.expect("it is there");
    view.show_link(&person, LinkId(1)).await.expect("shown");
    let shown = view.get(&person).await.expect("readable");
    let TargetOwned::Time(when) = at(5_000_000) else { panic!("a time") };
    assert_eq!(shown.selection.range.map(|range| (range.start, range.end)), Some((when, when)));
    let seen = shown.visible.range;
    assert_eq!(when.raw() - seen.start.raw(), seen.end.raw() - when.raw(), "in the middle");
    assert!(seen.start < seen.end);
}

#[tokio::test(start_paused = true)]
async fn a_link_to_a_source_opens_its_devices_view_once() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds([sw_commands::Commands::DEVICE_VIEW.to_owned()]);
    let (view, layouts, person) = (bench.served.view(), bench.served.layouts(), Bench::person());
    view.link(&person, source("pw0"), text("the port")).await.expect("pw0 is there");
    view.show_link(&person, LinkId(1)).await.expect("shown");
    let open = layouts.widgets(&person).await.expect("readable").into_inner();
    let [widget] = open.as_slice() else { panic!("one view: {open:?}") };
    assert_eq!(widget.kind.as_str(), sw_commands::Commands::DEVICE_VIEW);
    let Some(WidgetSourceOwned::Device(of)) = &widget.source else {
        panic!("of a device: {widget:?}")
    };
    assert_eq!(of.role.0.as_str(), "pw0");
    assert_eq!(bench.commands.take_reveals(), [], "a new one is in front already");

    view.show_link(&person, LinkId(1)).await.expect("shown");
    assert_eq!(layouts.widgets(&person).await.expect("readable").len(), 1, "the open one is kept");
    let session = bench.commands.focused();
    assert_eq!(bench.commands.take_reveals(), [Reveal { widget: widget.clone(), session }]);
}

#[tokio::test(start_paused = true)]
async fn an_agent_shows_a_link_only_while_the_person_follows_it() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds([sw_commands::Commands::DEVICE_VIEW.to_owned()]);
    let (view, agent) = (bench.served.view(), Bench::agent());
    view.link(&agent, at(5), text("the dip")).await.expect("room");
    view.link(&agent, source("pw0"), text("the port")).await.expect("pw0 is there");
    for link in [LinkId(1), LinkId(2)] {
        assert_eq!(refused(view.show_link(&agent, link).await), Some(ViewError::NotFollowed));
    }
    assert!(bench.served.layouts().widgets(&agent).await.expect("readable").is_empty(), "no view opened");
    view.follow(&Bench::person(), Bench::agent_id(), true).await.expect("the agent is there");
    for link in [LinkId(1), LinkId(2)] {
        view.show_link(&agent, link).await.expect("followed");
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_person_hands_over_is_one_line_on_the_prompt() {
    let bench = Bench::new();
    let program = Arc::new(Told::default());
    let shown = seated(&bench, Arc::clone(&program));
    assert_eq!(bench.commands.agents_here(), [(TILE, "Claude".to_owned())]);
    let what = HandOver {
        target: at(5),
        name: "I2C1".to_owned(),
        what: "I2C1, 12.4 ms\r".to_owned(),
    };
    bench.commands.hand_over(TILE, what.clone()).expect("it runs");
    assert_eq!(*program.0.lock().expect("no test panicked"), ["[sw:1 I2C1, 12.4 ms]"], "no Enter");
    bench.commands.agents().end(TILE);
    drop(shown);
    let ended = bench.commands.hand_over(TILE, what);
    assert_eq!(ended, Err(HandOverError::Tell(TellError::Ended)));
}

/// The session the calls of the bench's agent act on.
async fn agents_session(bench: &Bench) -> SessionId {
    bench.served.session().current(&Bench::agent()).await.expect("its project is open").id
}

#[tokio::test(start_paused = true)]
async fn an_agent_makes_another_project_its_default_unasked() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let session = bench.served.session();
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    assert_eq!(agents_session(&bench).await, SESSION, "not the one that came to the front");
    session.attach(&Bench::agent(), b).await.expect("its own default");
    assert_eq!(agents_session(&bench).await, b);
    session.attach(&Bench::person(), SESSION).await.expect("open");
    assert_eq!(agents_session(&bench).await, b, "a switch of the person changes no default");
}

#[tokio::test(start_paused = true)]
async fn an_agent_in_a_tile_stays_there_when_it_opens_a_project() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let session = bench.served.session();
    let made = session.new(&Bench::agent(), name("bench B")).await.expect("room for one more");
    assert_eq!(agents_session(&bench).await, SESSION, "after new");
    let demo = session.demo(&Bench::agent(), None).await.expect("the demo opens");
    assert_eq!(agents_session(&bench).await, SESSION, "after demo");
    let open: Vec<SessionId> = session.list(&Bench::agent()).await.expect("readable").iter().map(|one| one.id).collect();
    assert_eq!(open, [SESSION, made, demo], "each is there for the person, and its own empty one stays");
    assert_eq!(bench.commands.focused(), SESSION);
}

/// The agent goes on without a default: a call that names no project runs in none, whichever is open.
async fn goes_on(bench: &Bench, open: SessionId) {
    assert_eq!(bench.commands.agents().seats().len(), 1, "its program runs on");
    bench.commands.actors().me(AGENT).expect("its actor stays");
    let view = bench.served.view();
    let mark = |cx: CallContext| {
        let view = &view;
        async move { view.mark(&cx, at(5), text("here"), MarkerKind::Note).await }
    };
    let refused = mark(Bench::agent()).await.expect_err("no silent guess").to_string();
    assert!(refused.contains(&format!("{} \"", open.0)) && refused.contains("`project`"), "{refused}");
    let read = bench.served.session().current(&Bench::agent()).await;
    assert!(read.is_err(), "a read is no exception: {read:?}");
    let named = bench.commands.call_project(ConnectionId(AGENT.0), Some(open)).expect("open").expect("named");
    mark(named.fixed(&Bench::agent())).await.expect("the project it names");
    bench.served.session().attach(&Bench::agent(), open).await.expect("needs no project");
    mark(Bench::agent()).await.expect("its new default");
}

#[tokio::test(start_paused = true)]
async fn an_agent_goes_on_when_its_project_closes() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let session = bench.served.session();
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    // an empty one closes as the person leaves it
    let (view, person) = (bench.served.view(), Bench::person());
    view.mark(&person, at(1), text("kept"), MarkerKind::Note).await.expect("a marker");
    session.attach(&Bench::person(), SESSION).await.expect("open");
    session.project().discard_and_close(&Bench::person()).await.expect("closed");
    let open: Vec<SessionId> = session.list(&Bench::person()).await.expect("listed").iter().map(|one| one.id).collect();
    assert_eq!(open, [b]);
    goes_on(&bench, b).await;
}

#[tokio::test(start_paused = true)]
async fn the_untitled_project_after_the_only_one_is_nobodys_default() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
    assert_eq!(bench.commands.focused(), SESSION, "the session goes on, untitled");
    goes_on(&bench, SESSION).await;
}

#[tokio::test(start_paused = true)]
async fn a_link_leads_into_its_project_whichever_agent_wrote_it() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let (view, session) = (bench.served.view(), bench.served.session());
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    let first = view.link(&Bench::agent(), at(5), text("one")).await.expect("room");
    let there = bench.commands.call_project(ConnectionId(AGENT.0), Some(b)).expect("open").expect("named");
    let second = view.link(&there.fixed(&Bench::agent()), at(5), text("two")).await.expect("room");
    assert_eq!((first.as_str(), second.as_str()), ("sw:1/one", "sw:2/two"));
    let of = |link| bench.commands.session_of_link(LinkId(link));
    assert_eq!((of(1), of(2), of(3)), (Some(SESSION), Some(b), None));
    session.project().discard_and_close(&Bench::person()).await.expect("closed");
    let third = view.link(&Bench::agent(), at(9), text("three")).await.expect("room");
    assert_eq!((third.as_str(), of(2)), ("sw:3/three", None), "a number never comes twice");
}
