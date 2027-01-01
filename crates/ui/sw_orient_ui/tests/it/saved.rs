//! What a layout saves of the view, and the model that the project keeps.

use crate::bench::{is_at, put_playhead, recorded, window};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_api_types::DataPathOwned;
use sw_data::track_settings::{model_key, model_value};
use sw_orient_ui::OrientationWidget;
use sw_panel_testkit::{Bench, shows, texts, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// Where the mesh lies in the project.
pub(crate) const MESH_PATH: &str = "files/models/wedge.stl";
/// A mesh of four triangles.
pub(crate) const MESH: &str = "solid wedge
facet normal 0 0 -1
outer loop
vertex 0 0 0
vertex 0 1 0
vertex 2 0 0
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex 0 0 0
vertex 2 0 0
vertex 0 0 1
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 0 1
vertex 0 1 0
endloop
endfacet
facet normal 1 2 2
outer loop
vertex 2 0 0
vertex 0 1 0
vertex 0 0 1
endloop
endfacet
endsolid wedge
";

/// Puts the mesh `mesh` into the project at `path`, and makes it the model of the track with the key `key`.
pub(crate) fn choose_mesh(bench: &Bench, key: String, (path, mesh): (&str, &str)) {
    let served = bench.commands.clone().served();
    let part = NewPartOwned {
        path: DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path")),
        at: Bytes::new(0),
        content: PartContentOwned::Bytes(MaxLen::new(mesh.as_bytes().to_vec()).expect("one part")),
        is_last: true,
        replace: false,
        whole: Some(Bytes::new(mesh.len() as u64)),
    };
    block_on(served.data().put_file(&CallContext::local(), part)).expect("put in");
    let value = MaxLen::new(model_value(path)).expect("a short path");
    let key = MaxLen::new(key).expect("a short key");
    block_on(served.data().set_setting(&CallContext::local(), key, Some(value))).expect("set");
}

#[test]
fn the_camera_is_saved_with_the_layout_once_the_model_was_drawn() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    let saved = |view: &OrientationWidget| serde_json::to_value(view).expect("it saves");
    assert!(saved(&h.state().view)["camera"].is_null(), "no model yet, so nothing was looked at");
    put_playhead(&bench, 2_000);
    until(&mut h, "the model", |h| h.state().view.turned().is_some());
    let first = saved(&h.state().view);
    assert!(first["camera"].is_object(), "{first}");
    let again: OrientationWidget = serde_json::from_value(first.clone()).expect("it reads");
    let mut h = window(&bench, again);
    // a timeline that opens tells its own playhead, which is nowhere
    put_playhead(&bench, 2_000);
    until(&mut h, "the model again", |h| is_at(h.state().view.turned(), 2_000));
    assert_eq!(saved(&h.state().view)["camera"], first["camera"], "it looks from where it did");
}

#[test]
fn the_model_an_agent_chooses_is_shown() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    assert!(shows(&h, "Built-in body"), "{:?}", texts(&h));
    choose_mesh(&bench, model_key(imu.track), (MESH_PATH, MESH));
    until(&mut h, "the file's name", |h| shows(h, "models/wedge.stl"));
    put_playhead(&bench, 2_000);
    until(&mut h, "the model", |h| is_at(h.state().view.turned(), 2_000));
    assert!(!shows(&h, "does not read"), "{:?}", texts(&h));
}
