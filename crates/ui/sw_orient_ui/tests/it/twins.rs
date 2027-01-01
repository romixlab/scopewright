//! Two tracks of one label, each with a model of its own on its lane.

use crate::bench::{State, twins, window};
use crate::saved::{MESH, MESH_PATH, choose_mesh};
use egui_kittest::Harness;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::Data as _;
use sw_api_types::TrackRef;
use sw_data::track_settings::model_key;
use sw_orient_ui::OrientationWidget;
use sw_panel_testkit::until_some;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Where the mesh of the second track lies in the project.
const SHORT_PATH: &str = "files/models/short.stl";
/// Frames after which a lane shows a new model whole.
const RESTS: usize = 4;

/// The pixels of a lane.
type Pixels = Vec<[u8; 4]>;

/// What the lanes of `tracks` show now.
fn lanes(h: &mut Harness<'_, State>, tracks: [TrackRef; 2]) -> [Pixels; 2] {
    let scale = h.ctx.pixels_per_point();
    let rects = tracks.map(|track| h.state().timeline.lane_rect(track.track).expect("the lane is on screen"));
    let picture = h.render().expect("a picture");
    rects.map(|rect| {
        let [left, top] = [rect.min.x, rect.min.y].map(|at| (at * scale).ceil() as u32);
        let [right, bottom] = [rect.max.x, rect.max.y].map(|at| (at * scale).floor() as u32);
        (top..bottom)
            .flat_map(|y| (left..right).map(move |x| (x, y)))
            .map(|(x, y)| picture.get_pixel(x, y).0)
            .collect()
    })
}

/// What the lanes show once that of `tracks[nth]` is another picture than in `before`.
fn once_changed(h: &mut Harness<'_, State>, tracks: [TrackRef; 2], (nth, before): (usize, &[Pixels; 2])) -> [Pixels; 2] {
    until_some(h, "another model on the lane", |h| (lanes(h, tracks)[nth] != before[nth]).then_some(()));
    h.run_steps(RESTS);
    lanes(h, tracks)
}

#[test]
fn two_tracks_of_one_label_show_each_its_own_model() {
    let (bench, tracks) = twins();
    let mut h = window(&bench, OrientationWidget::on(tracks[0]));
    h.run_steps(RESTS);
    let built_in = lanes(&mut h, tracks);

    choose_mesh(&bench, model_key(tracks[0].track), (MESH_PATH, MESH));
    let one = once_changed(&mut h, tracks, (0, &built_in));
    assert!(one[1] == built_in[1], "the other track of the label keeps the built-in body");

    let short = MESH.replace("vertex 2 0 0", "vertex 0.2 0 0");
    choose_mesh(&bench, model_key(tracks[1].track), (SHORT_PATH, &short));
    let two = once_changed(&mut h, tracks, (1, &one));
    assert!(two[0] == one[0], "the first keeps its own");

    let served = bench.commands.clone().served();
    let key = MaxLen::new(model_key(tracks[0].track)).expect("a short key");
    block_on(served.data().set_setting(&CallContext::local(), key, None)).expect("taken back");
    let back = once_changed(&mut h, tracks, (0, &two));
    assert!(back[0] == built_in[0], "the built-in body again");
    assert!(back[1] == two[1], "the second keeps its own");
}
