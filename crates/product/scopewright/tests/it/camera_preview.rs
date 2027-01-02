//! The preview of a camera is on no picture, film, area or report that an agent gets or makes (CAM-4). It is of no project, so the
//! leave to see the frames of a project (CAM-3) does not show it either. The camera is made up; no test opens a real one.

use egui::{Color32, Rect, vec2};
use egui_kittest::kittest::Queryable as _;
use eventfull_camera_in::{FakeCamera, FakeInput, FakePace};
use futures_lite::future::{or, yield_now};
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::sw_api_types::{AnswerOwned, BlankedWhy, TileNumber, cut_list, cut_text};
use sw_api::sw_picture_api::video::{ClipId, Videos as _};
use sw_api::sw_picture_api::{LanePicture, PictureOwned, Pictures as _, SubjectOwned};
use sw_api::sw_report_api::{ReportDraftOwned, Reports as _};
use sw_camera_in::Counted;
use ve_report_ui::PICTURE;
use ve_widget::Widget;
use ve_widget::context::Context;
use vhrd_report::{Body, read_file};
use wire_weaver::CallContext;
use wire_weaver::ConnectionId;
use ww_si::{Nanos, Percent};

use crate::camera::{AGENT, PINK, agent, allowed, is_blanked, recorded, taken};
use crate::keep::{until, while_drawn};
use crate::lasso::give;
use crate::open::Answers;
use crate::project_layout::on_files;
use crate::report::{LOOKED_AT, SAVE, is_off, is_open, part as part_of_report, press};
use crate::settled::TestSession;
use crate::ui::{app_on, record_button};
use crate::video_live::{App, GREY, HOW, film_as, go_on, open, part, part_of, pictures, stop};

/// What the lamp in the made-up camera's picture is, over its lower half.
const LIT: Color32 = Color32::from_rgb(235, 235, 235);
/// The least of a preview that is [LIT].
const HALF: f64 = 0.3;
/// The most of a film's picture that may have the colour of a preview: what the encoder makes of an edge.
const EDGE_MAX: f64 = 0.0005;
/// What the preview in the Record panel is called.
const PREVIEW: &str = "Preview of Fake webcam";
/// The button that opens it, by the name a screen reader gives it.
const PREVIEWS: &str = "Preview Fake webcam";
/// The switch of a report that lets terminals, and all that told nothing, into its picture.
const TERMINALS: &str = "Terminals in the picture";

/// How the agent stands to the frames of its project's cameras, and whether it has the leave to see them. Neither shows a preview.
const LEAVES: [(&str, bool); 2] = [("without a leave", false), ("with the leave for its project", true)];

/// A tile that shows a preview, [PINK], in another place in each frame.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct LivePreview {
    frame: u8,
}

#[typetag::serde]
impl Widget for LivePreview {
    fn init(&mut self, _cx: &Context) {}

    fn moved(&mut self, _ctx: &egui::Context) {}

    fn base_title(&self) -> &'static str {
        "Live preview"
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        self.frame = self.frame.wrapping_add(1);
        let down = f32::from(self.frame % 8) * 9.0;
        let rect = Rect::from_min_size(ui.max_rect().min + vec2(10.0, 10.0 + down), vec2(160.0, 90.0));
        sw_panels::preview::tell(ui, rect);
        ui.painter().rect_filled(rect, 0.0, PINK);
    }
}

/// Opens the preview of a bright camera in the Record panel of `h`; where it is.
fn previewed(h: &mut App, session: &TestSession) -> Rect {
    let camera = FakeCamera::webcam().paced(FakePace::Stepped).with_flash(Nanos::new(0), Nanos::new(u64::MAX));
    let input = FakeInput::new([camera]);
    session.commands().use_cameras_of(Arc::new(Counted::new(input.clone())));
    record_button(h).click();
    until(h, "the camera is listed", |h| h.query_by_label(PREVIEWS).is_some());
    h.run_steps(4);
    h.get_by_label(PREVIEWS).click();
    until(h, "the camera is open", |h| h.query_by_label("Close Fake webcam").is_some());
    input.release(FakeCamera::WEBCAM_ID, 2);
    until(h, "its picture", |h| h.query_by_label(PREVIEW).is_some());
    h.run_steps(8);
    h.get_by_label(PREVIEW).rect()
}

/// What `call` of an agent answers while the person says yes to whatever is asked.
fn permitted<T: Send>(h: &mut App, session: &TestSession, call: impl Future<Output = T> + Send) -> T {
    let served = session.served();
    let answers = async {
        loop {
            let filter = ApprovalFilter { actor: None, pending: true };
            let pending = served.actors().approvals(&CallContext::local(), filter).await.expect("readable");
            for asked in pending.iter() {
                served
                    .actors()
                    .answer(&CallContext::local(), asked.id, AnswerOwned::Once)
                    .await
                    .expect("the person answers");
            }
            yield_now().await;
        }
    };
    while_drawn(h, or(call, answers))
}

/// The pixels of a picture of the whole window that lie in `spot`, in points.
fn cropped(h: &App, picture: &PictureOwned, spot: Rect) -> Vec<u8> {
    let image = eframe::icon_data::from_png_bytes(&picture.png).expect("a PNG file");
    let (width, scale) = (image.width as usize, image.width as f32 / h.ctx.content_rect().width());
    let (from, to) = (spot.min * scale, spot.max * scale);
    let rows = image.rgba.chunks_exact(width * 4).take(to.y as usize).skip(from.y as usize);
    rows.flat_map(|row| &row[from.x as usize * 4..to.x as usize * 4]).copied().collect()
}

/// The window as the caller of `cx` gets it, who is allowed to.
fn window(h: &mut App, session: &TestSession, cx: &CallContext) -> PictureOwned {
    let served = session.served();
    permitted(h, session, async { served.picture().window(cx, Percent::new(100)).await }).expect("the window is on the screen")
}

/// Holds each picture of the film `clip` to have nothing of `colour`.
fn has_none(session: &TestSession, clip: ClipId, colour: Color32) {
    let frames = pictures(session, clip);
    assert!(!frames.is_empty(), "it has pictures");
    for (n, frame) in frames.iter().enumerate() {
        assert!(part(frame, colour) < EDGE_MAX, "picture {n} shows the preview: {}", part(frame, colour));
    }
}

#[test]
fn a_picture_of_the_window_has_no_preview_for_an_agent_with_a_leave_or_without() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let spot = previewed(&mut h, &session).shrink(3.0);
    let person = window(&mut h, &session, &CallContext::local());
    let lit = part_of(&cropped(&h, &person, spot), LIT);
    assert!(lit > HALF, "the person sees it: {lit}");
    assert!(!is_blanked(&person), "{:?}", person.about.blanked);

    let agent = agent(&session);
    for (leave, has_leave) in LEAVES {
        if has_leave {
            allowed(&session, &agent);
        }
        let picture = window(&mut h, &session, &agent);
        let grey = part_of(&cropped(&h, &picture, spot), GREY);
        assert!(grey > 0.999, "{leave}, all of it is blank: {grey}");
        assert!(is_blanked(&picture), "{leave}, the agent is told why: {:?}", picture.about.blanked);
        let told = picture.about.widgets.iter().any(|widget| widget.name.as_str() == PREVIEW);
        assert!(!told, "{leave}, no widget there is told");
    }
}

/// The preview moves in each frame, so the pixels are of another place than those at the ask and at the answer.
#[test]
fn a_picture_of_a_tile_has_no_preview_that_moves_in_it() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let tile = SubjectOwned::Tile(open(&mut h, &session, Box::new(LivePreview::default())));
    let (_, pink) = taken(&mut h, &session, (&CallContext::local(), tile.clone()));
    assert!(pink > 0.0, "the person sees it");
    let agent = agent(&session);
    for (leave, has_leave) in LEAVES {
        if has_leave {
            allowed(&session, &agent);
        }
        for _ in 0..8 {
            let (picture, pink) = taken(&mut h, &session, (&agent, tile.clone()));
            assert_eq!(pink, 0.0, "{leave}, no pixel of it");
            assert!(is_blanked(&picture), "{leave}, the agent is told why: {:?}", picture.about.blanked);
        }
    }
}

/// What is drawn off screen is a lane or an XY view alone: a preview on the window is not on it, and is not named for it.
#[test]
fn a_lane_drawn_off_screen_has_nothing_of_a_preview() {
    let session = TestSession::new("roman", [1; 16]);
    let track = recorded(&session);
    let mut h = crate::ui::app_drawn(session.clone());
    open(&mut h, &session, Box::new(LivePreview::default()));
    let agent = agent(&session);
    allowed(&session, &agent);
    let lane = SubjectOwned::Lane(LanePicture {
        track: track.track,
        span: None,
        width: 800,
        height: 240,
        theme: None,
    });
    let (picture, pink) = taken(&mut h, &session, (&agent, lane));
    assert_eq!(pink, 0.0);
    assert!(!is_blanked(&picture), "{:?}", picture.about.blanked);
}

#[test]
fn a_film_of_an_agent_has_no_preview_with_a_leave_or_without() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let mut h = app_on(session.clone());
    let tile: TileNumber = open(&mut h, &session, Box::new(LivePreview::default()));
    let seen = film_as(&mut h, &session, &CallContext::local(), (SubjectOwned::Tile(tile), HOW));
    go_on(&mut h, &session, seen, 2);
    stop(&mut h, &session, seen);
    assert!(pictures(&session, seen).iter().any(|frame| part(frame, PINK) > EDGE_MAX), "the person films it");

    let agent = agent(&session);
    for (leave, has_leave) in LEAVES {
        if has_leave {
            allowed(&session, &agent);
        }
        let of_tile = film_as(&mut h, &session, &agent, (SubjectOwned::Tile(tile), HOW));
        let served = session.served();
        let begun = permitted(&mut h, &session, async { served.picture().video().start_window(&agent, HOW).await });
        let of_window = begun.expect("the person allows it");
        for clip in [of_tile, of_window] {
            go_on(&mut h, &session, clip, 4);
        }
        for clip in [of_tile, of_window] {
            let film = stop(&mut h, &session, clip);
            has_none(&session, clip, PINK);
            assert!(film.blanked.contains(&BlankedWhy::Camera), "{leave}, it says why: {:?}", film.blanked);
        }
    }
}

#[test]
fn an_area_over_a_preview_is_blank_for_its_agent_and_in_the_report_it_makes() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = crate::lasso::app(folder.path(), 1);
    h.state().app_mut().use_report_facts(crate::report::facts);
    let over = previewed(&mut h, &session).shrink(10.0);
    let (area, pixels) = give(&mut h, &session, (over, 0));
    let has_reason = area.about.blanked.iter().any(|blanked| blanked.why == BlankedWhy::Camera);
    assert_eq!(part_of(&pixels, LIT), 0.0, "no pixel of it");
    assert!(has_reason, "{:?}", area.about.blanked);

    let its = CallContext::local().with_connection(ConnectionId(AGENT));
    allowed(&session, &its);
    let served = session.served();
    let picture = while_drawn(&mut h, served.picture().take(&its, SubjectOwned::Area(area.id), Percent::new(100))).expect("its own");
    let image = eframe::icon_data::from_png_bytes(&picture.png).expect("a PNG file");
    assert_eq!(part_of(&image.rgba, LIT), 0.0, "nor with the leave for its project");
    assert!(is_blanked(&picture), "{:?}", picture.about.blanked);

    let draft = ReportDraftOwned {
        title: cut_text("Preview"),
        done: cut_text(""),
        expected: cut_text(""),
        seen: cut_text(""),
        guess: cut_text(""),
        areas: cut_list([area.id]),
    };
    let file = folder.path().join("report.zip");
    h.state().app_mut().use_picker(Arc::new(Answers::new(file.clone())));
    while_drawn(&mut h, served.reports().draft(&its, draft)).expect("the report opens");
    until(&mut h, "the report window", is_open);
    assert_eq!(in_report(&mut h, &file), 0.0, "nor in the report it makes");
}

/// The part of the picture in the open report that is [LIT], with all let in that a switch lets in, as saved to `file`.
fn in_report(h: &mut App, file: &Path) -> f64 {
    until(h, "its picture", |h| h.query_by_label(TERMINALS).is_some());
    press(h, TERMINALS);
    h.run_steps(LOOKED_AT);
    until(h, "it is drawn", |h| !is_off(h, SAVE));
    press(h, SAVE);
    until(h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    let report = read_file(file).expect("it reads back");
    let Some(Body::Png(png)) = part_of_report(&report, PICTURE) else {
        panic!("a picture: {:?}", report.parts)
    };
    part_of(&eframe::icon_data::from_png_bytes(png).expect("a PNG file").rgba, LIT)
}
