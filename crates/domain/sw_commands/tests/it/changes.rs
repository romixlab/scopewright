//! The change feed through the gate: each area's changes reach a follower once, a refused or empty one never, and a
//! cursor resumes it.

use crate::hub::{key, plug, role};
use crate::record::sources;
use crate::session::{cycle, name};
use crate::{AGENT, Bench};
use futures_lite::{StreamExt, future};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, CursorId, GrantEnd, SessionTime, TrackRef};
use sw_capture_api::{Capture as _, RecordSpecOwned};
use sw_devices_api::Hub as _;
use sw_layouts_api::Layouts as _;
use sw_session_api::{Change, ChangeKind, Revision, Session as _};
use sw_view_api::View as _;
use wire_weaver::call::ItemStream;
use wire_weaver::stream::{Cursor, Positioned, Run};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The agent's place in the change feed.
pub(crate) struct Follower {
    stream: ItemStream<Positioned<Change>>,
    cursor: Cursor,
    last: Option<Revision>,
}

impl Follower {
    pub(crate) async fn new(bench: &Bench) -> Self {
        let opened = bench.served.session().changes(&Bench::agent(), None).await;
        let ((), stream) = opened.expect("the stream opens").expect("from now on");
        let mut follower = Self::reading(stream).await;
        assert_eq!(follower.next().await, ChangeKind::Sources, "those of the device the bench mounts");
        follower
    }

    async fn reading(mut stream: ItemStream<Positioned<Change>>) -> Self {
        let Some(Ok(Positioned::Session(session))) = stream.next().await else {
            panic!("a stream starts with its session")
        };
        let pos = session.resume_from.unwrap_or(session.live_from);
        Self {
            stream,
            cursor: Cursor { session: session.session, pos },
            last: None,
        }
    }

    /// The next change, once it comes.
    async fn next(&mut self) -> ChangeKind {
        let item = self.stream.next().await.expect("the session goes on").expect("an item");
        let Positioned::Item { pos, units, value, .. } = item else {
            panic!("a change: {item:?}")
        };
        assert_eq!(pos, self.cursor.pos, "no hole");
        self.cursor.pos += units;
        self.last = Some(value.rev);
        value.what
    }

    /// What changed since the last look, with the run it came in.
    fn runs(&mut self) -> Vec<(Run, ChangeKind)> {
        let mut seen = Vec::new();
        while let Some(Some(item)) = future::block_on(future::poll_once(self.stream.next())) {
            if let Positioned::Item { pos, units, run, value, .. } = item.expect("an item") {
                assert_eq!(pos, self.cursor.pos, "no hole");
                self.cursor.pos += units;
                self.last = Some(value.rev);
                seen.push((run, value.what));
            }
        }
        seen
    }

    /// What changed since the last look.
    pub(crate) fn seen(&mut self) -> Vec<ChangeKind> {
        self.runs().into_iter().map(|(_, what)| what).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn an_act_changes_the_tapes_and_adds_an_item_to_its_lane() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let tape = cycle(&bench).await;
    let acts = bench.acts().await;
    let track = bench.commands.who_lane(Bench::person_id()).expect("the person's lane");
    let added = ChangeKind::Items {
        track: TrackRef { tape, track },
        range: acts[0].span,
        added: Count::new(1),
    };
    assert_eq!(follower.seen(), [ChangeKind::Tapes, added]);

    let session = bench.served.session();
    let cx = Bench::person();
    session.rename_tape(&cx, tape, name("plug test")).await.expect("a tape of the session");
    assert_eq!(follower.seen(), [ChangeKind::Tapes]);
    session.rename_tape(&cx, tape, name("plug test")).await.expect("a tape of the session");
    assert_eq!(follower.seen(), [], "its name already");
    session.remove_tape(&cx, tape).await.expect("a tape of the session");
    assert_eq!(follower.seen(), [ChangeKind::Tapes]);
}

#[tokio::test(start_paused = true)]
async fn an_approval_the_actors_and_the_grants_are_changes() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0).id;
    assert_eq!(follower.seen(), [ChangeKind::Approval(approval)], "asked");
    let grant = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    let actors = bench.served.actors();
    actors.answer(&Bench::person(), approval, grant).await.expect("the person answers");
    assert_eq!(follower.seen(), [ChangeKind::Grants, ChangeKind::Approval(approval)], "answered");
    call.await.expect("the task ends").expect("the cycle runs");
    assert!(matches!(follower.seen()[..], [ChangeKind::Tapes, ChangeKind::Items { .. }]), "and the act");

    actors.stop(&Bench::person(), None).await.expect("the person stops the agent");
    assert_eq!(follower.seen(), [ChangeKind::Actors, ChangeKind::Grants]);
    bench.commands.actors().leave(AGENT);
    assert_eq!(follower.seen(), [ChangeKind::Actors]);
}

#[tokio::test(start_paused = true)]
async fn the_view_and_the_layout_are_changes() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let cx = Bench::person();
    let view = bench.served.view();
    let at = Some(SessionTime::new(Nanos::new(1_000)));
    view.set_cursor(&cx, CursorId::A, at).await.expect("the person moves the cursor");
    assert_eq!(follower.seen(), [ChangeKind::View]);
    view.set_cursor(&cx, CursorId::A, at).await.expect("the person moves the cursor");
    view.set_cursor(&Bench::agent(), CursorId::B, at).await.expect_err("nobody follows the agent");
    view.point(&Bench::agent(), None, None).await.expect("the agent points");
    assert_eq!(follower.seen(), [], "the same place, a refused move, the presence");

    let layouts = bench.served.layouts();
    let kind = MaxLen::new("terminal".to_owned()).expect("short");
    let widget = layouts.open_widget(&cx, kind, None).await.expect("a known kind");
    assert_eq!(follower.seen(), [ChangeKind::Layout]);
    layouts.save(&cx, name("UART debug")).await.expect("a new name");
    assert_eq!(follower.seen(), [ChangeKind::View, ChangeKind::Layout], "the view names its layout");
    layouts.close_widget(&cx, widget).await.expect("open");
    assert_eq!(follower.seen(), [ChangeKind::Layout]);
}

#[tokio::test(start_paused = true)]
async fn the_devices_and_their_roles_are_changes_and_reading_them_is_none() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let cx = Bench::person();
    let hub = bench.served.hub();
    let both = [ChangeKind::Devices, ChangeKind::Roles];
    let (b1, _) = plug(&bench, "B1");
    assert_eq!(follower.seen(), both, "it arrived and got a role");
    hub.devices(&cx).await.expect("the hub runs");
    hub.roles(&cx).await.expect("the hub runs");
    assert_eq!(follower.seen(), [], "a reader that follows up starts nothing");

    hub.bind(&cx, role("dut"), key(&b1)).await.expect("a found device");
    assert_eq!(follower.seen(), both, "the device shows its role");
    hub.pin(&cx, role("dut"), true).await.expect("bound");
    assert_eq!(follower.seen(), [ChangeKind::Roles]);
    let label = Some(MaxLen::new("the good one".to_owned()).expect("short"));
    hub.label(&cx, key(&b1), label).await.expect("a found device");
    assert_eq!(follower.seen(), [ChangeKind::Devices]);
    hub.connect(&cx, role("dut")).await.expect("bound");
    assert_eq!(follower.seen(), [ChangeKind::Devices], "it is open");
    assert_eq!(follower.next().await, ChangeKind::Sources, "its streams came");
    hub.disconnect(&cx, role("dut")).await.expect("connected");
    assert_eq!(follower.seen(), [ChangeKind::Devices]);
    assert_eq!(follower.next().await, ChangeKind::Sources, "its streams went");
    bench.hub.unplug(&b1);
    assert_eq!(follower.seen(), both);
}

#[tokio::test(start_paused = true)]
async fn a_hub_that_goes_away_and_comes_back_is_a_change_of_the_devices() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    plug(&bench, "B1");
    follower.seen();
    bench.hub.set_running(false);
    assert_eq!(follower.seen(), [ChangeKind::Devices], "the hub went away");
    bench.hub.set_running(true);
    assert_eq!(follower.seen(), [ChangeKind::Devices], "the hub is back");
}

#[tokio::test(start_paused = true)]
async fn a_follower_comes_back_to_its_place() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let cx = Bench::person();
    let view = bench.served.view();
    let at = |nanos| Some(SessionTime::new(Nanos::new(nanos)));
    view.set_cursor(&cx, CursorId::A, at(1)).await.expect("the person moves the cursor");
    follower.seen();
    let Follower { cursor, last, .. } = follower;
    plug(&bench, "B1");

    let session = bench.served.session();
    let agent = Bench::agent();
    let missed = [ChangeKind::Devices, ChangeKind::Roles];
    let resumed = session.changes_resume(&agent, cursor).await.expect("its cursor is kept");
    let mut resumed = Follower::reading(resumed).await;
    assert_eq!(resumed.runs(), missed.map(|what| (Run::Backfill, what)));
    let ((), after) = session.changes(&agent, last).await.expect("the stream opens").expect("a revision it saw");
    let mut after = Follower::reading(after).await;
    assert_eq!(after.runs(), missed.map(|what| (Run::Live, what)));

    view.set_cursor(&cx, CursorId::A, at(2)).await.expect("the person moves the cursor");
    assert_eq!(resumed.runs(), [(Run::Live, ChangeKind::View)]);
    assert_eq!(after.runs(), [(Run::Live, ChangeKind::View)]);

    let other = Cursor { session: !cursor.session, pos: 0 };
    assert!(session.changes_resume(&agent, other).await.is_err(), "another process's cursor");
}

#[tokio::test(start_paused = true)]
async fn a_recording_changes_the_tapes_and_the_capture() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    let cx = Bench::person();
    let capture = bench.served.capture();
    let spec = || RecordSpecOwned {
        sources: Some(sources("pw0", &["console[0].received"])),
        name: None,
    };
    let both = [ChangeKind::Tapes, ChangeKind::Capture];
    capture.record(&cx, spec()).await.expect("a tape");
    assert_eq!(follower.seen(), both);
    capture.record(&cx, spec()).await.expect_err("one recording at a time");
    assert_eq!(follower.seen(), [], "a refused call");
    capture.stop(&cx).await.expect("a recording runs");
    assert_eq!(follower.seen(), both);
}
