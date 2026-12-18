//! Spilled untitled projects left in the untitled folder by an earlier quit or crash, offered back at the next
//! start through the gate: `session.untitled` lists them, `session.open` opens one back with what it held,
//! `session.discard_untitled` removes one unopened (PLAT-20).

use crate::edits::{on, text, time};
use crate::project::scratch;
use crate::session::{cycle, refused};
use crate::{Bench, WALL_ZERO};
use sw_api::Scopewright as _;
use sw_commands::Limits;
use sw_session_api::{Project as _, Session as _, SessionError, Threads as _};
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
        let [folder] = scratch(&bench).try_into().expect("one scratch folder");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2_419_200);
        for entry in std::fs::read_dir(&folder).expect("the scratch folder reads") {
            let entry = entry.expect("an entry");
            if entry.file_type().expect("a kind").is_file() {
                let file = std::fs::File::options().write(true).open(entry.path()).expect("opened");
                file.set_modified(old).expect("the mtime moves");
            }
        }
        let Bench { root, .. } = bench;
        root
    };

    let bench = Bench::on_files_again(root, RECORD, WALL_ZERO, Limits::default());
    let cx = Bench::person();
    let session = bench.served.session();
    assert!(
        session.untitled(&cx).await.expect("readable").is_empty(),
        "left past session.untitled_keep_days, removed"
    );
    assert!(scratch(&bench).is_empty(), "removed from disk too");
}
