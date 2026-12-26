//! What a person always allows on this PC (AI-42), through the gate: one yes holds in the next run of the app.

use crate::{Bench, WALL_ZERO};
use sw_actors::{Connection, Joining, Tile};
use sw_actors_api::{Actors as _, ActorsError, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, AnswerOwned, Face, KeepsOwned};
use sw_commands::Limits;
use sw_updates_api::Updates as _;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};

/// The connection of a tile's agent.
const CLAUDE: Connection = Connection(60);

fn claude() -> CallContext {
    CallContext::local().with_connection(ConnectionId(CLAUDE.0))
}

/// Claude joins `bench` from a tile.
fn joins(bench: &Bench) {
    let joining = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let tile = Tile::here(5).running("Claude");
    bench
        .commands
        .actors()
        .join_named(CLAUDE, (&joining, tile), bench.commands.now())
        .expect("it joins");
}

/// Claude looks for a newer release, which sends a question out of this PC and asks the person first.
fn looks_out(bench: &Bench) -> tokio::task::JoinHandle<()> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        // this bench has no updater: whether the call was let through is all that counts
        served.updates().check(&claude()).await.err();
    })
}

/// Every approval of the run so far.
async fn questions(bench: &Bench) -> usize {
    let all = ApprovalFilter { actor: None, pending: false };
    bench.served.actors().approvals(&Bench::person(), all).await.expect("readable").len()
}

#[tokio::test(start_paused = true)]
async fn one_yes_for_always_lets_the_next_run_of_the_app_go_on_unasked() {
    let bench = Bench::on_files();
    joins(&bench);
    let first = looks_out(&bench);
    let asked = bench.pending().await.remove(0);
    assert!(matches!(asked.keeps, KeepsOwned::For { .. }), "{:?}", asked.keeps);
    let actors = bench.served.actors();
    let by_itself = actors.answer(&claude(), asked.id, AnswerOwned::Always).await;
    assert!(by_itself.is_err(), "an agent answers nothing: {by_itself:?}");
    actors.answer(&Bench::person(), asked.id, AnswerOwned::Always).await.expect("the person answers");
    first.await.expect("it ends");
    let folder = sw_paths::Folders::under(bench.root.path().to_owned()).allowed_agents();
    assert!(folder.join("grants.json").is_file(), "it is kept in the app's folder");

    let Bench { root, commands, served, .. } = bench;
    drop((commands, served));
    let bench = Bench::on_files_again(root, [8; 16], WALL_ZERO, Limits::default());
    joins(&bench);
    looks_out(&bench).await.expect("it ends");
    assert_eq!(questions(&bench).await, 0, "no question");
    let actors = bench.served.actors();
    let read = actors.kept_grants(&claude()).await;
    assert!(matches!(read, Err(CallError::Api(ActorsError::NotAPerson))), "{read:?}");
    let kept = actors.kept_grants(&Bench::person()).await.expect("the person reads them");
    let [grant] = &**kept.grants else { panic!("one: {kept:?}") };
    let by_itself = actors.revoke(&claude(), grant.id).await;
    assert!(matches!(by_itself, Err(CallError::Api(ActorsError::NotAPerson))), "{by_itself:?}");
    actors.revoke(&Bench::person(), grant.id).await.expect("taken back");
    let third = looks_out(&bench);
    assert_eq!(bench.pending().await.len(), 1, "it asks again");
    third.abort();
}
