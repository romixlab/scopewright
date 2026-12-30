//! Undo, redo and revert go on over a save (SCR-8): what was done before it is taken back after it.

use crate::edits::comment;
use crate::project::at as project_at;
use crate::{Bench, WALL_ZERO};
use sw_api::Scopewright as _;
use sw_api_types::EntryRef;
use sw_commands::Limits;
use sw_session_api::{History as _, Project as _, Session as _};

/// What the Edit menu offers to undo and to redo.
fn offered(bench: &Bench) -> (Option<String>, Option<String>) {
    let steps = bench.commands.next_steps(bench.commands.focused());
    (steps.undo.map(|step| step.edit.did), steps.redo.map(|step| step.edit.did))
}

async fn two_comments(bench: &Bench) -> EntryRef {
    comment(bench, &Bench::person(), "one").await;
    comment(bench, &Bench::person(), "two").await
}

/// An undo, a redo and a revert of `last`, the second comment.
async fn goes_on(bench: &Bench, last: EntryRef) {
    let (cx, comment) = (Bench::person(), Some("add a comment".to_owned()));
    let session = bench.served.session();
    let history = session.history();
    assert_eq!(offered(bench), (comment.clone(), None), "the save took nothing off the menu");
    history.undo(&cx).await.expect("the second comment, made before the save");
    assert_eq!(offered(bench), (comment.clone(), comment.clone()));
    history.redo(&cx).await.expect("the second comment again");
    history.revert(&cx, last).await.expect("the second comment by its entry");
}

#[tokio::test(start_paused = true)]
async fn undo_goes_on_over_the_first_save() {
    let bench = Bench::on_files();
    let last = two_comments(&bench).await;
    let file = project_at(&bench.root.path().join("first.wwt"));
    bench.served.session().project().save_as(&Bench::person(), file).await.expect("saved");
    goes_on(&bench, last).await;
}

#[tokio::test(start_paused = true)]
async fn undo_goes_on_over_a_plain_save() {
    let bench = Bench::on_files();
    let file = bench.root.path().join("opened.wwt");
    bench.served.session().project().save_as(&Bench::person(), project_at(&file)).await.expect("saved");
    let Bench { commands, served, device, hub, root, .. } = bench;
    drop((commands, served, device, hub));
    let bench = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    bench.served.session().open(&Bench::person(), project_at(&file)).await.expect("it opens");
    let last = two_comments(&bench).await;
    bench.served.session().project().save(&Bench::person()).await.expect("saved");
    goes_on(&bench, last).await;
}
