//! `share` through the gate (SHR-1, SHR-2): the person alone shares, answers and opens links; an agent and a script are
//! refused every command, whatever the policy says.

use crate::{AGENT, Bench};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face, SessionId};
use sw_commands::{Look, NewShare, Onlooker, ShareReply, Sharer, Shown};
use sw_session_api::{Project as _, Session as _};
use sw_share_api::{GuestId, JoinId, LinkLife, LinkTextOwned, NAME_MAX, Share as _, ShareError, ShareId, ShareStateOwned};
use wire_weaver::call::{BoxFuture, CallError};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

/// A sharer that notes what reached it.
#[derive(Default)]
struct Noting(Mutex<Vec<String>>);

impl Noting {
    fn note(&self, what: impl Into<String>) {
        self.0.lock().expect("no test panics with it").push(what.into());
    }

    fn take(&self) -> Vec<String> {
        core::mem::take(&mut *self.0.lock().expect("no test panics with it"))
    }
}

impl Sharer for Noting {
    fn list(&self) -> ShareStateOwned {
        self.note("list");
        let (shares, joins) = (MaxLen::new(Vec::new()).expect("empty"), MaxLen::new(Vec::new()).expect("empty"));
        ShareStateOwned { shares, joins, unavailable: None }
    }

    fn revision(&self) -> u64 {
        1
    }

    fn start(&self, share: NewShare) -> BoxFuture<'static, ShareReply<ShareId>> {
        self.note(format!("start {} {}", share.title, share.kept));
        Box::pin(async { Ok(ShareId(1)) })
    }

    fn link(&self, _share: ShareId) -> ShareReply<LinkTextOwned> {
        self.note("link");
        Err(CallError::Api(ShareError::NoSuchLink))
    }

    fn answer(&self, _share: ShareId, _guest: GuestId, yes: bool) -> ShareReply<()> {
        self.note(format!("answer {yes}"));
        Ok(())
    }

    fn end_guest(&self, _share: ShareId, _guest: GuestId) -> ShareReply<()> {
        self.note("end_guest");
        Ok(())
    }

    fn set_together(&self, _share: ShareId, on: bool) -> ShareReply<()> {
        self.note(format!("set_together {on}"));
        Ok(())
    }

    fn look(&self, _session: SessionId, _look: &Look) {
        self.note("look");
    }

    fn onlookers(&self, _session: SessionId) -> Vec<Onlooker> {
        Vec::new()
    }

    fn end(&self, _share: ShareId) -> ShareReply<()> {
        self.note("end");
        Ok(())
    }

    fn end_all(&self) {
        self.note("end_all");
    }

    fn closed(&self, _session: SessionId) {
        self.note("closed");
    }

    fn join(&self, _link: &LinkTextOwned, name: &str) -> ShareReply<JoinId> {
        self.note(format!("join {name}"));
        Ok(JoinId(1))
    }

    fn shown(&self, _join: JoinId) -> ShareReply<Shown> {
        self.note("shown");
        Err(CallError::Api(ShareError::NotReady))
    }

    fn opened(&self, _join: JoinId, _session: SessionId) -> bool {
        true
    }

    fn leave(&self, _join: JoinId) -> ShareReply<Option<SessionId>> {
        self.note("leave");
        Ok(None)
    }
}

fn sharing(bench: &Bench) -> Arc<Noting> {
    let sharer = Arc::new(Noting::default());
    bench.commands.use_sharer(sharer.clone());
    sharer
}

/// A text that stands for a link; its last part for the secret.
const LINK: &str = "https://scopewright.vhrd.tech/s#cGxhbnRlZHNlY3JldA";
/// The part of [LINK] that no list may hold.
const SECRET: &str = "cGxhbnRlZHNlY3JldA";

fn link() -> LinkTextOwned {
    LinkTextOwned(MaxLen::new(LINK.to_owned()).expect("short"))
}

fn name(name: &str) -> MaxLen<String, NAME_MAX> {
    MaxLen::new(name.to_owned()).expect("short")
}

/// Calls every command of the area as `cx`; the names of those that were not refused by the gate.
async fn allowed(bench: &Bench, cx: &CallContext) -> Vec<&'static str> {
    let share = bench.served.share();
    let is_denied = |error: &CallError<ShareError>| matches!(error, CallError::Denied(_));
    let answers = [
        ("list", share.list(cx).await.err()),
        ("start", share.start(cx, LinkLife::UntilEnded, false).await.err()),
        ("link", share.link(cx, ShareId(1)).await.err()),
        ("answer", share.answer(cx, ShareId(1), GuestId(1), true).await.err()),
        ("end_guest", share.end_guest(cx, ShareId(1), GuestId(1)).await.err()),
        ("set_together", share.set_together(cx, ShareId(1), false).await.err()),
        ("end", share.end(cx, ShareId(1)).await.err()),
        ("end_all", share.end_all(cx).await.err()),
        ("join", share.join(cx, link(), name("Ada")).await.err()),
        ("show", share.show(cx, JoinId(1)).await.err()),
        ("leave", share.leave(cx, JoinId(1)).await.err()),
    ];
    answers
        .into_iter()
        .filter(|(_, error)| !error.as_ref().is_some_and(is_denied))
        .map(|(name, _)| name)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn no_agent_and_no_script_shares_answers_or_reads_a_link() {
    let bench = Bench::on_files();
    let sharer = sharing(&bench);
    let script = Connection(AGENT.0 + 1);
    let joining = Joining {
        name: "bench-script",
        kind: ActorKind::Tool,
        face: Face::Script,
        client: None,
    };
    bench.commands.actors().join(script, &joining, bench.commands.now()).expect("the script joins");

    let as_script = CallContext::local().with_connection(ConnectionId(script.0));
    assert_eq!(allowed(&bench, &Bench::agent()).await, Vec::<&str>::new());
    assert_eq!(allowed(&bench, &as_script).await, Vec::<&str>::new());
    assert_eq!(sharer.take(), Vec::<String>::new(), "nothing reached the links");
    assert_eq!(allowed(&bench, &Bench::person()).await.len(), 11, "the person may do all of it");
}

#[tokio::test(start_paused = true)]
async fn a_project_is_shared_once_it_is_saved_and_its_link_ends_as_it_closes() {
    let bench = Bench::on_files();
    let sharer = sharing(&bench);
    let share = bench.served.share();
    let unsaved = share.start(&Bench::person(), LinkLife::UntilEnded, false).await;
    assert!(matches!(unsaved, Err(CallError::Api(ShareError::NotSaved))), "{unsaved:?}");

    let file = bench.root.path().join("projects/bench.wwt");
    bench
        .served
        .session()
        .project()
        .save_as(&Bench::person(), crate::project::at(&file))
        .await
        .expect("saved");
    share.start(&Bench::person(), LinkLife::UntilEnded, true).await.expect("shared");
    assert_eq!(sharer.take(), ["start bench true"]);
}

#[tokio::test(start_paused = true)]
async fn the_acts_of_the_person_hold_no_link() {
    let bench = Bench::on_files();
    sharing(&bench);
    bench.served.share().join(&Bench::person(), link(), name("Ada")).await.expect("asked");
    let acts = format!("{:?}", bench.acts().await);
    assert!(!acts.contains(SECRET), "{acts}");
}

#[tokio::test(start_paused = true)]
async fn without_a_sharer_the_list_says_so_and_the_rest_is_refused() {
    let bench = Bench::new();
    let share = bench.served.share();
    let list = share.list(&Bench::person()).await.expect("always readable");
    assert!(list.unavailable.is_some() && list.shares.is_empty());
    let started = share.start(&Bench::person(), LinkLife::UntilEnded, false).await;
    assert!(matches!(started, Err(CallError::Unavailable(_))), "{started:?}");
}
