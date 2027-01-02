//! Pictures saved as SVG (FILE-41) by the real app: a lane drawn for the file, a tile and the window as they are on screen, with
//! the names of what is on them and without what the PNG hides.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{TileNumber, TrackId};
use sw_api::sw_picture_api::{LanePicture, PictureSize, PictureTheme, Pictures as _, SubjectOwned, TimelinePictureOwned};
use sw_scene_ui::picture_ask::{EXPORT, SavePicker, TITLE, WINDOW, set_picker};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Percent;

use crate::camera::{agent, allowed, recorded};
use crate::keep::{until, while_drawn};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::ui::app_drawn;
use crate::video_live::App;

/// What no SVG holds: what runs, leads away or tells of the PC.
const NEVER: [&str; 7] = ["<script", "<a ", "<foreignObject", "onload=", "onclick=", "file:", "javascript:"];

/// The app on a project with a camera, decoded to one colour, and the folder it lives in.
fn app() -> (tempfile::TempDir, TestSession, App, TrackId) {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let track = recorded(&session);
    let h = app_drawn(session.clone());
    (folder, session, h, track.track)
}

/// The SVG of `what` that the caller of `cx` saves as `name`, and its size.
fn saved(
    h: &mut App,
    (session, folder): (&TestSession, &Path),
    (cx, what, name): (&CallContext, SubjectOwned, &str),
) -> (String, PictureSize) {
    let path = MaxLen::new(name.to_owned()).expect("short");
    let size = while_drawn(h, session.served().picture().save(cx, what, Percent::new(100), path)).expect("saved");
    (checked(folder, name, size), size)
}

/// The text of the file `name` below `folder`, which is an SVG of `size`.
fn checked(folder: &Path, name: &str, size: PictureSize) -> String {
    let file = found(folder, name).expect("the file is in the projects folder");
    let svg = std::fs::read_to_string(file).expect("text");
    assert_eq!(u32::try_from(svg.len()).expect("small"), size.length.get(), "its length is told");
    assert!(svg.contains("<svg ") && svg.ends_with("</svg>\n"), "a whole SVG");
    for never in NEVER {
        assert!(!svg.contains(never), "{never} in {name}");
    }
    assert!(!svg.contains(&folder.display().to_string()), "no path of the PC in {name}");
    svg
}

fn found(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(folder).ok()?.filter_map(|entry| Some(entry.ok()?.path())).collect();
    entries.sort();
    let is_it = |path: &&PathBuf| path.file_name() == Path::new(name).file_name();
    let here = entries.iter().find(is_it).cloned();
    here.or_else(|| entries.iter().find_map(|entry| found(entry, name)))
}

/// The path of `name` in `folder`: one of a person is used as it is given.
fn whole(folder: &Path, name: &str) -> String {
    folder.join(name).display().to_string()
}

/// The tiles on screen.
fn shown(h: &mut App, session: &TestSession) -> Vec<(TileNumber, String)> {
    let tiles = while_drawn(h, session.served().picture().tiles(&CallContext::local())).expect("the app answers");
    let shown = tiles.iter().filter(|tile| tile.is_shown && !tile.is_private);
    shown.map(|tile| (tile.tile, tile.title.to_string())).collect()
}

#[test]
fn a_lane_is_saved_in_both_themes_with_its_name_over_the_shapes() {
    let (folder, session, mut h, track) = app();
    let place = (&session, folder.path());
    let person = CallContext::local();
    let lane = |theme| SubjectOwned::Lane(LanePicture { track, span: None, width: 800, height: 240, theme: Some(theme) });
    let (light, size) = saved(&mut h, place, (&person, lane(PictureTheme::Light), &whole(folder.path(), "light.svg")));
    let (dark, _) = saved(&mut h, place, (&person, lane(PictureTheme::Dark), &whole(folder.path(), "dark.svg")));
    assert_eq!((size.width, size.height), (800, 240), "in points");
    assert_ne!(light, dark);
    for svg in [&light, &dark] {
        assert!(svg.contains("class=\"sw-lane\""), "the lane has a group");
        assert!(svg.contains("<text"), "its name is text");
    }
}

#[test]
fn the_lanes_of_cameras_hold_no_picture_for_an_agent_until_it_is_allowed() {
    let (folder, session, mut h, _) = app();
    let place = (&session, folder.path());
    let agent = agent(&session);
    let every = || {
        let tracks = MaxLen::new(Vec::new()).expect("none");
        SubjectOwned::Timeline(TimelinePictureOwned { tracks, span: None, width: 900, height: 500, theme: None })
    };
    let (hidden, _) = saved(&mut h, place, (&agent, every(), "hidden.svg"));
    assert!(hidden.contains("class=\"sw-lane\""), "the lane is named");
    assert!(hidden.contains("#6e6e76"), "and blank");
    allowed(&session, &agent);
    let (seen, _) = saved(&mut h, place, (&agent, every(), "seen.svg"));
    assert!(!seen.contains("#6e6e76"), "nothing is blank once it is allowed");
}

#[test]
fn a_tile_holds_its_own_texts_and_the_window_those_of_all() {
    let (folder, session, mut h, _) = app();
    let place = (&session, folder.path());
    let person = CallContext::local();
    let tiles = shown(&mut h, &session);
    let (tile, title) = tiles.first().cloned().expect("a tile is on screen");
    let (svg, size) = saved(&mut h, place, (&person, SubjectOwned::Tile(tile), &whole(folder.path(), "tile.svg")));
    assert!(size.width > 0 && size.height > 0);
    assert_eq!(svg.matches("class=\"sw-tile\"").count(), 1, "one tile");
    assert!(svg.contains(&format!("data-name=\"{title}\"")), "named {title}");

    let path = MaxLen::new(whole(folder.path(), "window.svg")).expect("short");
    let size = while_drawn(&mut h, session.served().picture().save_window(&person, Percent::new(100), path)).expect("saved");
    assert_eq!((size.width, size.height), (1100, 700));
    let window = checked(folder.path(), "window.svg", size);
    assert_eq!(window.matches("class=\"sw-tile\"").count(), tiles.len(), "every tile on screen: {tiles:?}");
    assert!(window.matches("<text").count() > svg.matches("<text").count(), "the window has more on it");
}

/// The answer to the dialog for the file: this path, and what the file was first called.
struct Goes(PathBuf, Mutex<Vec<PathBuf>>);

impl SavePicker for Goes {
    fn save(&self, suggested: PathBuf, _label: String, _extension: String) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        self.1.lock().expect("no test panicked").push(suggested);
        let path = self.0.clone();
        Box::pin(async move { Ok(Some(path)) })
    }
}

/// Opens the dialog from the File menu.
fn dialog(h: &mut App) {
    h.get_by_label("File").click();
    h.run_steps(2);
    h.get_by_label("Export a tile as a picture…").click();
    until(h, "the dialog opens", |h| h.query_by_label(TITLE).is_some());
}

#[test]
fn a_person_exports_a_tile_from_the_file_menu() {
    let (folder, session, mut h, _) = app();
    // no extension: the format chosen gives it
    let picker = Arc::new(Goes(folder.path().join("picked"), Mutex::default()));
    set_picker(&h.ctx, picker.clone());
    let (_, title) = shown(&mut h, &session).first().cloned().expect("a tile is on screen");
    dialog(&mut h);
    let is_off = |h: &App| h.get_by_role_and_label(Role::Button, EXPORT).accesskit_node().is_disabled();
    assert!(is_off(&h), "nothing is chosen");
    h.get_all_by_role_and_label(Role::RadioButton, &title).next().expect("the tile is listed").click();
    h.run_steps(2);
    assert!(!is_off(&h), "a tile is chosen");
    h.get_by_role_and_label(Role::Button, EXPORT).click();
    until(&mut h, "the file is told", |h| h.query_all_by_label_contains("The picture is in").next().is_some());
    let svg = std::fs::read_to_string(folder.path().join("picked.svg")).expect("the file is where the person said");
    assert_eq!(svg.matches("class=\"sw-tile\"").count(), 1, "the tile alone");
    assert!(!svg.contains(TITLE), "the dialog is not on it");
    let suggested = picker.1.lock().expect("no test panicked").clone();
    assert_eq!(suggested, [PathBuf::from(format!("{}.svg", title.trim()))]);
}

#[test]
fn a_person_exports_the_window_as_a_png() {
    let (folder, _session, mut h, _) = app();
    let file = folder.path().join("all.png");
    set_picker(&h.ctx, Arc::new(Goes(file.clone(), Mutex::default())));
    dialog(&mut h);
    h.get_by_role_and_label(Role::RadioButton, WINDOW).click();
    h.get_by_role_and_label(Role::RadioButton, "PNG").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, EXPORT).click();
    until(&mut h, "the file is told", |h| h.query_all_by_label_contains("The picture is in").next().is_some());
    let png = std::fs::read(&file).expect("the file is where the person said");
    let image = eframe::icon_data::from_png_bytes(&png).expect("a PNG file");
    assert_eq!((image.width, image.height), (1100, 700));
}
