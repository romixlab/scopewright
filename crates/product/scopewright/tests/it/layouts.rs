//! The window's layouts (PLAT-9): saved under the app's data folder, with the roles a person pinned.

use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::Layouts as _;
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;

use scopewright::session::Session;

#[test]
fn the_session_saves_layouts_under_the_data_folder() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = Session::new("roman", [1; 16]);
    let name = || MaxLen::new("bench".to_owned()).expect("short");
    let layouts = session.served().layouts();
    let before = futures_lite::future::block_on(layouts.save(&CallContext::local(), name()));
    assert!(before.is_err(), "no folder yet: {before:?}");

    session.keep_layouts_under(root.path().to_owned());
    futures_lite::future::block_on(layouts.save(&CallContext::local(), name())).expect("a new name");
    assert!(root.path().join("layouts/saved/bench.json").exists());
}
