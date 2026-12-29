//! Spilled untitled projects left in the untitled folder by an earlier quit or crash, offered back at the next
//! start through the gate: `session.untitled` lists them, `session.open` opens one back with what it held,
//! `session.discard_untitled` removes one unopened (PLAT-20).

use crate::edits::{on, text, time};
use crate::project::{at, scratch};
use crate::session::{cycle, refused};
use crate::{Bench, TokioTasks, WALL_ZERO};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::{Commands, Limits};
use sw_session_api::{KeptOwned, Project as _, RecentKind, Session as _, SessionError, Threads as _};
use ww_api::prelude::MaxLen;

/// The record of the bench's first session, so a restart on the same root opens the same one.
const RECORD: [u8; 16] = [7; 16];

/// Puts a comment on the session, so its project holds a user item: not removed as empty.
async fn commented(bench: &Bench) {
    let tags = MaxLen::new(Vec::new()).expect("none");
    bench
        .served
        .session()
        .threads()
        .comment(&Bench::person(), on(&[time(10)]), text("do not lose me"), tags)
        .await
        .expect("put");
}

#[tokio::test(start_paused = true)]
async fn a_spilled_session_is_listed_and_opens_back_with_what_it_held() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        commented(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        assert_eq!(scratch(&bench).len(), 1, "one scratch folder");
        let Bench { root, .. } = bench;
        root
    };

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    let found = session.untitled(&cx).await.expect("readable");
    let [recovered] = found.as_slice() else {
        panic!("one spilled session: {found:?}")
    };
    assert!(recovered.bytes.get() > 0, "{recovered:?}");

    let path = recovered.path.clone();
    session.open(&cx, path).await.expect("opened back");
    let items = session.threads().user_items(&cx, None, 50).await.expect("readable");
    assert_eq!(items.items.len(), 1, "the comment comes back: {items:?}");
    assert!(session.untitled(&cx).await.expect("readable").is_empty(), "removed from the list once opened");
}

#[tokio::test(start_paused = true)]
async fn a_spilled_session_is_discarded_unopened() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        commented(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let [folder] = scratch(&bench).try_into().expect("one scratch folder");
        let Bench { root, .. } = bench;
        (root, folder)
    };
    let (root, folder) = root;

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    let found = session.untitled(&cx).await.expect("readable");
    let [recovered] = found.as_slice() else {
        panic!("one spilled session: {found:?}")
    };

    session.discard_untitled(&cx, recovered.path.clone()).await.expect("discarded");
    assert!(session.untitled(&cx).await.expect("readable").is_empty(), "removed from the list");
    assert!(!folder.exists(), "removed from disk");
    assert_eq!(
        refused(session.discard_untitled(&cx, recovered.path.clone()).await),
        Some(SessionError::NotFound),
        "discarded already"
    );
}

#[tokio::test(start_paused = true)]
async fn an_old_or_empty_spilled_session_is_not_offered_back() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let [spilled] = scratch(&bench).try_into().expect("one scratch file");
        let Bench { root, .. } = bench;
        (root, spilled)
    };
    // once the app is gone, as its quit writes the file
    let (root, spilled) = root;
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2_419_200);
    let file = std::fs::File::options().write(true).open(&spilled).expect("opened");
    file.set_modified(old).expect("the mtime moves");
    drop(file);

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    assert!(
        session.untitled(&cx).await.expect("readable").is_empty(),
        "left past session.untitled_keep_days, removed"
    );
    assert!(scratch(&bench).is_empty(), "removed from disk too");
}

#[tokio::test(start_paused = true)]
async fn recent_lists_saved_and_untitled_projects_each_marked() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        commented(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let projects = bench.root.path().join("projects");
        std::fs::create_dir_all(&projects).expect("the folder");
        std::fs::write(projects.join("saved.wwt"), b"a project").expect("a project file");
        std::fs::write(projects.join("notes.txt"), b"not a project").expect("another file");
        let Bench { root, .. } = bench;
        root
    };

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let listed = bench.served.session().recent(&cx).await.expect("readable");
    let kinds: Vec<_> = listed.iter().map(|found| found.kind).collect();
    assert_eq!(kinds.len(), 2, "one saved, one untitled: {listed:?}");
    assert!(
        kinds.contains(&RecentKind::Saved) && kinds.contains(&RecentKind::Untitled),
        "each marked: {kinds:?}"
    );
    assert!(listed[0].age <= listed[1].age, "newest first: {listed:?}");
    let untitled = listed.iter().find(|found| found.kind == RecentKind::Untitled).expect("the spill");
    bench.served.session().open(&cx, untitled.path.clone()).await.expect("a recent project opens");
}

/// A project opened from outside the projects folder is recent for the person, also after a new start; an agent is not told
/// where it lies.
#[tokio::test(start_paused = true)]
async fn a_project_opened_from_elsewhere_is_recent_for_the_person_alone() {
    let elsewhere = tempfile::tempdir().expect("another folder");
    let given = elsewhere.path().join("given.wwt");
    let cx = Bench::person();
    let made = Bench::on_files();
    cycle(&made).await;
    made.served.session().project().save_as(&cx, at(&given)).await.expect("saved");
    made.commands.quit();

    let bench = Bench::on_files();
    assert!(bench.served.session().recent(&cx).await.expect("readable").is_empty(), "nothing opened yet");
    bench.served.session().open(&cx, at(&given)).await.expect("opened");
    bench.commands.quit();
    let Bench { root, .. } = bench;

    let bench = Bench::on_files_again(root, [8; 16], WALL_ZERO, Limits::default());
    let session = bench.served.session();
    let listed = session.recent(&cx).await.expect("readable");
    let [found] = listed.as_slice() else {
        panic!("the one opened: {listed:?}")
    };
    assert_eq!((&found.path, found.kind), (&at(&given), RecentKind::Saved));
    assert!(session.recent(&Bench::agent()).await.expect("readable").is_empty(), "not the agent's to know");
}

#[tokio::test(start_paused = true)]
async fn without_a_disk_nothing_is_recent_and_no_folder_is_shown() {
    let bench = Bench::new();
    let cx = Bench::person();
    let session = bench.served.session();
    assert!(session.recent(&cx).await.expect("readable").is_empty(), "no projects folder, no projects");
    assert!(session.open_projects_folder(&cx).await.is_err(), "no folder to show");
}

#[tokio::test(start_paused = true)]
async fn a_recovered_session_stays_untitled_and_saves_only_into_the_projects_folder() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        commented(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let Bench { root, .. } = bench;
        root
    };

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    let found = session.untitled(&cx).await.expect("readable");
    let [recovered] = found.as_slice() else {
        panic!("one spilled session: {found:?}")
    };
    session.open(&cx, recovered.path.clone()).await.expect("opened back");

    let current = session.current(&cx).await.expect("the recovered session");
    assert_eq!(current.path, None, "no name yet: its file lies in the untitled folder");
    let storage = session.project().storage(&cx).await.expect("readable");
    assert!(
        matches!(storage.kept, KeptOwned::Spilled { .. }),
        "it lies in the untitled folder: {:?}",
        storage.kept
    );
    assert!(
        session.project().save(&cx).await.is_err(),
        "Save asks for a name, it never writes the untitled folder"
    );
    let suggested = session.project().suggest_path(&cx).await.expect("a free name");
    let projects = bench.root.path().join("projects");
    assert!(
        std::path::Path::new(suggested.0.as_str()).starts_with(&projects),
        "suggested in the projects folder: {suggested:?}"
    );

    session.project().save_as(&cx, suggested.clone()).await.expect("saved under a name");
    assert_eq!(session.current(&cx).await.expect("the session").path, Some(suggested), "it goes on there");
    assert!(scratch(&bench).is_empty(), "the untitled file is gone once saved");
}

#[tokio::test(start_paused = true)]
async fn a_recovered_session_closes_only_once_its_data_is_discarded() {
    let root = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        cycle(&bench).await;
        commented(&bench).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let Bench { root, .. } = bench;
        root
    };
    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    let [file] = scratch(&bench).try_into().expect("one scratch file");
    session.open(&cx, at(&file)).await.expect("opened back");

    assert!(session.current(&cx).await.expect("the session").unsaved, "the app asks before a close");
    assert!(session.project().close(&cx).await.is_err(), "refused: a close would remove the only copy");
    assert!(file.exists(), "the data stays");
    session.project().discard_and_close(&cx).await.expect("discarded");
    assert!(!file.exists(), "gone once the person said so");
}

#[tokio::test(start_paused = true)]
async fn closing_a_scratch_file_another_process_writes_leaves_it() {
    let writer = Bench::on_files();
    let cx = Bench::person();
    cycle(&writer).await;
    writer.served.session().project().spill(&cx).await.expect("spilled");
    let [file] = scratch(&writer).try_into().expect("one scratch file");

    let folders = sw_paths::Folders::under(writer.root.path().to_owned());
    let reader = Bench::made_on(tempfile::tempdir().expect("a scratch folder"), WALL_ZERO, |actors, clock, _root| {
        Commands::on_files(actors, clock, Arc::new(TokioTasks), folders, [8; 16], Limits::default()).expect("an untitled project")
    });
    let session = reader.served.session();
    session.open(&cx, at(&file)).await.expect("opened to read");
    assert!(session.current(&cx).await.expect("the session").read_only);
    session.project().discard_and_close(&cx).await.expect("closed");
    assert!(file.exists(), "the writer's data stays");
}
