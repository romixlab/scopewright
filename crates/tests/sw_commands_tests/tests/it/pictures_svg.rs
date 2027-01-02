//! Pictures saved as files through the gate (FILE-41): an SVG has the rules of the PNG, and the window asks each time.

use crate::Bench;
use crate::pictures::{FULL, OWN, shown, tile};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::AreaId;
use sw_commands::{Framed, Viewer};
use sw_picture_api::{PictureError, Pictures as _, SubjectOwned};
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;
use ww_si::Count;

#[tokio::test(start_paused = true)]
async fn a_picture_saved_as_an_svg_keeps_the_rules_of_the_png() {
    let bench = Bench::on_files();
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    let (_seat, app) = shown(&bench);
    let save = |what: SubjectOwned, path: &str| {
        let (served, path) = (bench.served.clone(), MaxLen::new(path.to_owned()).expect("short"));
        tokio::spawn(async move { served.picture().save(&Bench::agent(), what, FULL, path).await })
    };
    for path in ["shots/peak.svg", "shots/loud.SVG"] {
        save(tile(1), path).await.expect("the call runs").expect("written");
        let wanted = app.wanted().pop().expect("the picture");
        assert_eq!(wanted.viewer, Viewer::Agent { own: Some(OWN) }, "seen as the PNG is");
    }
    let files = svgs(bench.root.path());
    assert_eq!(files, [b"<svg/>", b"<svg/>"], "the SVG of the app, as it is");
    let again = save(tile(1), "shots/peak.svg").await.expect("the call runs");
    assert_eq!(refused(again), Some(PictureError::NotWritten), "it is there already");
    let private = save(tile(4), "private.svg").await.expect("the call runs");
    assert_eq!(refused(private), Some(PictureError::Private));
    let area = save(SubjectOwned::Area(AreaId(1)), "area.svg")
        .await
        .expect("the call runs")
        .expect_err("it is kept as pixels");
    assert_eq!(area.kind(), Some(ErrorKind::Common), "{area:?}");
    assert_eq!(svgs(bench.root.path()).len(), 2, "none of the refused ones left a file");
}

/// What the SVG files below `folder` hold.
fn svgs(folder: &std::path::Path) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).expect("a folder").map(|entry| entry.expect("readable").path()) {
        if entry.is_dir() {
            all.extend(svgs(&entry));
        } else if entry.extension().is_some_and(|extension| extension == "svg") {
            all.push(std::fs::read(entry).expect("readable"));
        }
    }
    all
}

#[tokio::test(start_paused = true)]
async fn a_file_of_the_window_asks_the_person_each_time() {
    let bench = Bench::on_files();
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    let (_seat, app) = shown(&bench);
    for (taken, path) in ["window.svg", "window.png"].into_iter().enumerate() {
        let (served, path) = (bench.served.clone(), MaxLen::new(path.to_owned()).expect("short"));
        let call = tokio::spawn(async move { served.picture().save_window(&Bench::agent(), FULL, path).await });
        tokio::task::yield_now().await;
        assert_eq!(app.wanted().len(), taken, "nothing is taken before the answer");
        bench.approve_next().await;
        call.await.expect("the call runs").expect("written");
        let wanted = app.wanted();
        let wanted = wanted.last().expect("the picture");
        assert_eq!((&wanted.view, &wanted.viewer), (&Framed::Window, &Viewer::Allowed));
    }
}
