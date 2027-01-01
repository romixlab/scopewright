//! The secret of a link is told by its text alone.

use crate::kit::{Pc, until};
use sw_commands::Sharer as _;
use sw_share_api::{LinkLife, LinkTextOwned};
use ww_api::prelude::MaxLen;

/// The part of `link` after `#`, which holds its secret.
fn secret(link: &str) -> &str {
    link.split_once('#').expect("a link has one").1
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_a_debug_print_and_an_error_hold_no_secret() {
    let (owner, guest) = (Pc::new(), Pc::new());
    let (share, link) = owner.link().await;
    let text = LinkTextOwned(MaxLen::new(link.clone()).expect("short"));
    let join = guest.shares.join(&text, "Ada").expect("a link");
    owner.shares.end(share).expect("ended");
    until("it is told", || !guest.list().joins.is_empty()).await;
    let printed = [
        format!("{text:?}"),
        format!("{:?} {:?}", owner.list(), guest.list()),
        format!("{:?} {:?}", owner.shares, guest.shares),
        format!("{:?}", owner.shares.link(share)),
        format!("{:?}", guest.shares.shown(join).err()),
    ];
    for printed in printed {
        assert!(!printed.contains(secret(&link)), "{printed}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_is_not_kept_leaves_nothing_on_the_disk() {
    let pc = Pc::new();
    pc.link().await;
    assert!(!pc.root.path().join("app/shares").exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_link_lies_in_a_file_of_the_person_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let pc = Pc::new();
    pc.link_of(LinkLife::UntilEnded, true).await;
    let folder = sw_paths::Folders::under(pc.root.path().join("app")).shares();
    let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o077;
    assert_eq!(mode(&folder), 0, "the folder");
    // the lock beside it holds nothing
    let files = std::fs::read_dir(&folder).expect("the folder").map(|file| file.expect("an entry").path());
    let modes: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|kind| kind == "json"))
        .map(|file| mode(&file))
        .collect();
    assert_eq!(modes, [0]);
}
