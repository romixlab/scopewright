//! Tracks an agent or a script made, and files the person imported, are taken back and brought back over a save (SCR-8).

use super::{append, finish, item, items, one, volts};
use crate::edits::comment;
use crate::files::sound;
use crate::project::at as project_at;
use crate::scripts::person;
use crate::session::refused;
use crate::sound::clip;
use crate::{Bench, WALL_ZERO};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::eventfull_core::{Actor, ActorId, EntryRef, UndoKinds};
use sw_api_types::{RunId, TrackRef};
use sw_capture_api::{Capture as _, TrackFilterOwned, TrackKind};
use sw_commands::Limits;
use sw_script_api::ScriptUse;
use sw_script_rhai::Rhai;
use sw_session_api::{History as _, Project as _, Session as _, SessionError};
use sw_settings::ScriptsSettings;

/// A script that makes a track and fills it.
const MAKES: &str = r#"
let pace = #{ start: now(), period: q("1 ms"), channels: 1 };
let made = capture.create_tracks(#{ tracks: [#{ name: "x", kind: "Series", unit: "V", sampled: pace }] });
capture.append_samples(made[0], [0.0, 1.0, 2.0], ());
"#;

/// The runs whose tracks are listed.
async fn listed(bench: &Bench) -> BTreeSet<RunId> {
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&Bench::person(), all, None, 50).await.expect("the tracks are listed");
    page.tracks.iter().map(|info| info.track.run).collect()
}

/// A track of the agent with one item, finished.
async fn made(bench: &Bench) -> TrackRef {
    let track = one(bench, TrackKind::Points).await;
    append(bench, track, vec![item(1, volts(1.0))]).await.expect("open");
    finish(bench, track).await.expect("its maker finishes it");
    track
}

async fn save_as(bench: &Bench, file: &Path) {
    bench.served.session().project().save_as(&Bench::person(), project_at(file)).await.expect("saved");
}

async fn save(bench: &Bench) {
    bench.served.session().project().save(&Bench::person()).await.expect("saved");
}

/// Ends the app and opens `file` in a new one, the agent in its project.
async fn opened_again(bench: Bench, file: &Path) -> Bench {
    let Bench { commands, served, device, hub, root, .. } = bench;
    // the project file is free once the app is gone
    drop((commands, served, device, hub));
    let bench = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    bench.served.session().open(&Bench::person(), project_at(file)).await.expect("it opens");
    bench.agent_to_front().await;
    bench
}

/// The agent undoes and redoes the making of `track`, beside which `others` stay.
async fn away_and_back(bench: &Bench, track: TrackRef, others: &BTreeSet<RunId>) {
    let (session, agent) = (bench.served.session(), Bench::agent());
    let before = items(bench, track).await;
    assert_eq!(before.len(), 1);
    session.history().undo(&agent).await.expect("the agent's own entry");
    assert_eq!(&listed(bench).await, others, "exactly its tracks go");
    session.history().redo(&agent).await.expect("the entry undone");
    let mut all = others.clone();
    all.insert(track.run);
    assert_eq!(listed(bench).await, all, "and come back");
    assert_eq!(items(bench, track).await, before, "with their items");
}

#[tokio::test(start_paused = true)]
async fn an_agents_tracks_go_and_come_back_after_each_kind_of_save() {
    let bench = Bench::on_files();
    let others = BTreeSet::from([made(&bench).await.run]);
    let track = made(&bench).await;
    save_as(&bench, &bench.root.path().join("first.wwt")).await;
    away_and_back(&bench, track, &others).await;
    save(&bench).await;
    away_and_back(&bench, track, &others).await;
    save_as(&bench, &bench.root.path().join("second.wwt")).await;
    away_and_back(&bench, track, &others).await;
}

#[tokio::test(start_paused = true)]
async fn an_agents_tracks_go_and_come_back_in_a_file_opened_again() {
    let bench = Bench::on_files();
    let file = bench.root.path().join("kept.wwt");
    let others = BTreeSet::from([made(&bench).await.run]);
    let track = made(&bench).await;
    save_as(&bench, &file).await;
    let bench = opened_again(bench, &file).await;
    away_and_back(&bench, track, &others).await;
    bench.served.session().history().undo(&Bench::agent()).await.expect("the agent's own entry");
    save(&bench).await;
    let bench = opened_again(bench, &file).await;
    assert_eq!(listed(&bench).await, others, "undone before it was saved");
    bench.served.session().history().redo(&Bench::agent()).await.expect("undone before it was opened");
    assert_eq!(items(&bench, track).await.len(), 1, "its data is there");
}

#[tokio::test(start_paused = true)]
async fn edits_made_after_the_save_stay() {
    let bench = Bench::on_files();
    let track = made(&bench).await;
    save_as(&bench, &bench.root.path().join("first.wwt")).await;
    let note = comment(&bench, &Bench::person(), "a spike").await;
    let file = bench.root.path().join("after.wav");
    clip(&file);
    let import = sound(&bench, file.to_str().expect("text"), None).await;
    away_and_back(&bench, track, &BTreeSet::from([import.run])).await;
    bench.served.session().history().undo(&Bench::agent()).await.expect("the agent's own entry");
    assert_eq!(listed(&bench).await, BTreeSet::from([import.run]));
    let state = bench.commands.captures().store().project().state();
    assert!(state.items.contains_key(&note), "the comment");
}

/// The entry that the next undo of `actor` takes back.
fn next_of(bench: &Bench, actor: ActorId) -> EntryRef {
    let step = bench.commands.captures().store().undo_next_by(Actor { id: actor, session: 0 }, UndoKinds::NONE);
    step.expect("it made an entry").edit
}

#[tokio::test(start_paused = true)]
async fn the_person_takes_back_an_agents_tracks_by_their_entry() {
    let bench = Bench::on_files();
    let kept = made(&bench).await;
    made(&bench).await;
    save_as(&bench, &bench.root.path().join("first.wwt")).await;
    let entry = next_of(&bench, Bench::agent_id());
    let told = bench.commands.edit_told(bench.commands.focused(), entry).expect("an open session");
    assert_eq!(told.did, "add tracks");
    bench.served.session().history().revert(&Bench::person(), entry).await.expect("taken back");
    assert_eq!(listed(&bench).await, BTreeSet::from([kept.run]));
}

#[tokio::test(start_paused = true)]
async fn an_entry_made_before_the_project_was_opened_is_taken_back() {
    let bench = Bench::on_files();
    let file = bench.root.path().join("kept.wwt");
    let kept = made(&bench).await;
    made(&bench).await;
    save_as(&bench, &file).await;
    let entry = next_of(&bench, Bench::agent_id());
    let bench = opened_again(bench, &file).await;
    bench.served.session().history().revert(&Bench::person(), entry).await.expect("taken back");
    assert_eq!(listed(&bench).await, BTreeSet::from([kept.run]));
}

#[tokio::test(start_paused = true)]
async fn all_an_agent_did_is_taken_back_after_a_save() {
    let bench = Bench::on_files();
    let mine = comment(&bench, &Bench::person(), "mine").await;
    made(&bench).await;
    let theirs = comment(&bench, &Bench::agent(), "theirs").await;
    made(&bench).await;
    save_as(&bench, &bench.root.path().join("first.wwt")).await;
    let (session, agent) = (bench.served.session(), Bench::agent());
    for step in ["the second tracks", "the comment", "the first tracks"] {
        session.history().undo(&agent).await.expect(step);
    }
    assert_eq!(refused(session.history().undo(&agent).await), Some(SessionError::NothingToUndo));
    assert!(listed(&bench).await.is_empty());
    let items = bench.commands.captures().store().project().state().items.clone();
    assert!(items.contains_key(&mine), "the person's own stays");
    assert!(!items.contains_key(&theirs));
}

#[tokio::test(start_paused = true)]
async fn an_import_of_the_person_goes_and_comes_back_after_a_save() {
    let bench = Bench::on_files();
    let (session, cx) = (bench.served.session(), Bench::person());
    let track = made(&bench).await;
    let file = bench.root.path().join("take.wav");
    clip(&file);
    let import = sound(&bench, file.to_str().expect("text"), None).await;
    let project = bench.root.path().join("first.wwt");
    save_as(&bench, &project).await;
    session.history().undo(&cx).await.expect("the import");
    assert_eq!(listed(&bench).await, BTreeSet::from([track.run]));
    save(&bench).await;
    let bench = opened_again(bench, &project).await;
    bench.served.session().history().redo(&cx).await.expect("undone before it was opened");
    assert_eq!(listed(&bench).await, BTreeSet::from([track.run, import.run]));
}

/// A script's thread runs in the time of the PC, so this test does too.
#[tokio::test]
async fn a_scripts_tracks_are_taken_back_after_a_save() {
    let bench = Bench::on_files();
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let kept = made(&bench).await;
    let script = person(&bench).create("sweep", ScriptUse::Program, MAKES).await;
    person(&bench).runs_through(script).await;
    let all = listed(&bench).await;
    assert_eq!(all.len(), 2, "the script made its track");
    save_as(&bench, &bench.root.path().join("first.wwt")).await;
    let state = bench.commands.captures().store().project().state();
    let named = state.actors.iter().find(|(_, actor)| actor.name.as_str().starts_with("sweep"));
    let (maker, _) = named.expect("the project names the script");
    let entry = next_of(&bench, *maker);
    bench.served.session().history().revert(&Bench::person(), entry).await.expect("taken back");
    assert_eq!(listed(&bench).await, BTreeSet::from([kept.run]), "exactly the script's");
}
