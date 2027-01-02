//! What a person always allows on this PC (AI-42), through the gate: one yes holds in the next run of the app.

use crate::{Bench, WALL_ZERO};
use std::collections::BTreeSet;
use sw_actors::{Connection, Joining, Tile, counted, is_guarded};
use sw_actors_api::{Actors as _, ActorsError, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, AnswerOwned, Effects, Face, KeepsOwned, NotKept, TileNumber};
use sw_commands::Limits;
use sw_layouts_api::Layouts as _;
use sw_picture_api::Pictures as _;
use sw_updates_api::Updates as _;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};
use ww_si::Percent;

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

/// Claude downloads the newest release, which reaches out of this PC and asks the person first.
fn downloads(bench: &Bench) -> tokio::task::JoinHandle<()> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        // this bench has no updater: whether the call was let through is all that counts
        served.updates().download(&claude()).await.err();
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
    let first = downloads(&bench);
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
    downloads(&bench).await.expect("it ends");
    assert_eq!(questions(&bench).await, 0, "no question");
    let actors = bench.served.actors();
    let read = actors.kept_grants(&claude()).await;
    assert!(matches!(read, Err(CallError::Api(ActorsError::NotAPerson))), "{read:?}");
    let kept = actors.kept_grants(&Bench::person()).await.expect("the person reads them");
    let [grant] = &**kept.grants else { panic!("one: {kept:?}") };
    let by_itself = actors.revoke(&claude(), grant.id).await;
    assert!(matches!(by_itself, Err(CallError::Api(ActorsError::NotAPerson))), "{by_itself:?}");
    actors.revoke(&Bench::person(), grant.id).await.expect("taken back");
    let third = downloads(&bench);
    assert_eq!(bench.pending().await.len(), 1, "it asks again");
    third.abort();
}

/// Claude calls the command at `path`, on a task of its own.
fn calls(bench: &Bench, path: &'static str) -> tokio::task::JoinHandle<()> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        let (cx, full) = (claude(), Percent::new(100));
        let shell = MaxLen::new("Shell".to_owned()).expect("short");
        // whether the call asked is all that counts
        match path {
            "layouts.rename" => drop(served.layouts().rename(&cx, crate::session::name("a"), crate::session::name("b")).await),
            "picture.private_tile" => drop(served.picture().private_tile(&cx, shell, TileNumber(4), full).await),
            "picture.window" => drop(served.picture().window(&cx, full).await),
            "picture.save_window" => {
                let path = MaxLen::new("window.svg".to_owned()).expect("short");
                drop(served.picture().save_window(&cx, full, path).await);
            }
            "updates.switch" => drop(served.updates().switch(&cx, MaxLen::new("0.1.0".to_owned()).expect("short")).await),
            _ => panic!("{path} is none of these"),
        }
    })
}

/// A kept yes to send data out and one to save do not cover a picture of what is private, nor another release.
#[tokio::test(start_paused = true)]
async fn a_picture_of_the_window_and_another_release_ask_whatever_is_kept() {
    let bench = Bench::on_files();
    joins(&bench);
    let actors = bench.served.actors();
    for (call, path) in [
        (downloads(&bench), "updates.download"),
        (calls(&bench, "layouts.rename"), "layouts.rename"),
    ] {
        let asked = bench.pending().await.into_iter().find(|asked| asked.path.as_str() == path);
        let Some(asked) = asked else {
            // the yes before covers it
            call.await.expect("it ends");
            continue;
        };
        actors.answer(&Bench::person(), asked.id, AnswerOwned::Always).await.expect("kept");
        call.await.expect("it ends");
    }
    for path in ["picture.private_tile", "picture.save_window", "picture.window", "updates.switch"] {
        let call = calls(&bench, path);
        let asked = bench.pending().await.remove(0);
        assert_eq!(asked.path.as_str(), path);
        assert_eq!(asked.keeps, KeepsOwned::Not { why: NotKept::Guarded }, "{path}");
        call.abort();
        call.await.expect_err("it was ended");
    }
}

/// The commands with an effect on the disk or out of this PC that a kept yes may cover. A new one goes in here, or into the
/// list of `sw_actors::is_guarded`, on purpose.
const COVERED: [&str; 40] = [
    "actors.set_policy",
    "areas.give",
    "charts.draw",
    "data.attach",
    "data.detach",
    "data.keep_on_pc",
    "data.open_outside",
    "data.remove_on_pc",
    "data.rename_on_pc",
    "data.take_out",
    "firmware.check",
    "hub.discover",
    "layouts.delete",
    "layouts.export",
    "layouts.import",
    "layouts.rename",
    "layouts.replace",
    "layouts.save",
    "library.save_i2c_list",
    "picture.save",
    "picture.video.save",
    "reports.issue",
    "reports.save",
    "reports.send",
    "scripts.clear_far_texts",
    "scripts.start.set",
    "session.can.send",
    "session.can.send_every",
    "session.compare",
    "session.exports.start",
    "session.inputs.watch_register",
    "session.project.rename",
    "session.project.save",
    "session.project.save_as",
    "session.project.spill",
    "updates.check",
    "updates.download",
    "updates.follow",
    "updates.pause",
    "updates.resume",
];

/// The commands below `level` that count as saving or as sending out for an agent.
fn reaching(level: &ApiLevelOwned, prefix: &str, api: &ApiBundleOwned, found: &mut BTreeSet<String>) {
    for item in &level.items {
        let path = format!("{prefix}{}", item.ident);
        let effects = counted(item.effects());
        if matches!(item.kind, ApiItemKindOwned::Trait { .. }) {
            let below = item.get_as_level(api).expect("an area's level is in the bundle");
            reaching(below, &format!("{path}."), api, found);
        } else if effects.contains(Effects::PERSIST) || effects.contains(Effects::OUTBOUND) {
            found.insert(path);
        }
    }
}

#[test]
fn every_command_that_saves_or_sends_is_decided_for_kept_yeses() {
    let (api, mut found) = (sw_commands::api(), BTreeSet::new());
    reaching(&api.root, "", &api, &mut found);
    // the gate refuses these to all but the person, so no yes is asked for them
    found.retain(|path| !path.starts_with("share."));
    let (guarded, covered): (BTreeSet<_>, BTreeSet<_>) = found.into_iter().partition(|path| is_guarded(path));
    assert_eq!(guarded.len(), 9, "{guarded:?}");
    assert_eq!(covered, COVERED.map(str::to_owned).into(), "a new command is decided on purpose");
}
