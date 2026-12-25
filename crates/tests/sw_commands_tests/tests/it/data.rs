//! The area `data` through the gate (DATA-1, DATA-9).

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, DataError, EntryQueryOwned, EntrySort, PathError};
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;

fn path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"))
}

fn all_of(place: DataPlaceOwned, under: Option<&str>) -> EntryQueryOwned {
    EntryQueryOwned {
        place,
        under: under.map(path),
        kind: None,
        text: None,
        sort: EntrySort::Path,
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_project_and_this_pc_list_no_entries() {
    let bench = Bench::new();
    let cx = Bench::agent();
    for place in [DataPlaceOwned::Project, DataPlaceOwned::Pc] {
        let page = bench.served.data().list(&cx, all_of(place, Some("data/sweeps")), None).await.expect("readable");
        assert!(page.entries.is_empty());
        assert_eq!((page.left_out.get(), page.next), (0, None));
    }
    assert!(bench.served.data().settings(&cx, None).await.expect("readable").settings.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_place_not_attached_and_a_path_of_no_root_are_refused() {
    let bench = Bench::new();
    let cx = Bench::person();
    let nowhere = DataPlaceOwned::Attached(MaxLen::new("lab".to_owned()).expect("a short name"));
    let listed = bench.served.data().list(&cx, all_of(nowhere, None), None).await;
    assert!(matches!(listed, Err(CallError::Api(DataError::Path { why: PathError::NoPlace }))), "{listed:?}");
    let listed = bench.served.data().list(&cx, all_of(DataPlaceOwned::Project, Some("etc/passwd")), None).await;
    assert!(matches!(listed, Err(CallError::Api(DataError::Path { why: PathError::Malformed }))), "{listed:?}");
}

/// The gate refuses an agent before the command runs; the person's call reaches it, and is told it is not built.
#[tokio::test(start_paused = true)]
async fn no_agent_opens_a_file_outside_the_app() {
    let bench = Bench::new();
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: path("files/tool.sh") };
    let agents = bench.served.data().open_outside(&Bench::agent(), at.clone()).await;
    let persons = bench.served.data().open_outside(&Bench::person(), at).await;
    assert_eq!(agents.expect_err("refused").kind(), Some(ErrorKind::Denied));
    assert_ne!(persons.expect_err("no store of entries is built").kind(), Some(ErrorKind::Denied));
}
