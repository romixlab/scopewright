//! What the person is told of a film that ended, and the question when the disk runs short.

use crate::{clip, is_off, press, saved, window};
use egui::{Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_api::sw_api_types::{cut_list, cut_text};
use sw_api::sw_picture_api::video::{ClipEnd, ClipId, ClipInfoOwned, ClipSound, ClipStateOwned};
use sw_api::sw_session_api::JobId;
use sw_video_ui::{NoteAsk, Notes, Told};
use ww_si::{Bytes, Count};

#[derive(Default)]
struct Window {
    notes: Notes,
    clips: Vec<Told>,
    asking: Vec<ClipId>,
    asked: Vec<NoteAsk>,
}

fn draw(s: &mut Window, ui: &mut Ui) {
    let now = ui.input(|input| input.time);
    s.notes.follow(now, &s.clips, &s.asking);
    s.asked.extend(s.notes.show_quiet(ui));
    s.asked.extend(s.notes.show(ui.ctx(), Bytes::new(10 << 30)));
}

fn told(info: ClipInfoOwned) -> Harness<'static, Window> {
    window(vec2(800.0, 600.0), |_| Window { clips: vec![Told { info, by: None }], ..Window::default() }, draw)
}

#[test]
fn a_saved_video_is_told_with_its_four_buttons() {
    let mut h = told(saved(1));
    h.get_by_label("Video saved, 0:42, 9.1 MB");
    for button in ["Play", "Show in folder", "Copy for sending", "Delete"] {
        press(&mut h, button);
    }
    let one = ClipId(1);
    assert_eq!(
        h.state().asked,
        [
            NoteAsk::Play(one),
            NoteAsk::Folder(one),
            NoteAsk::CopyForSending(one),
            NoteAsk::Delete(one)
        ]
    );
    h.get_by_label("Video saved, 0:42, 9.1 MB");
    h.state_mut().clips.clear();
    h.run_steps(2);
    assert!(
        h.query_by_label("Video saved, 0:42, 9.1 MB").is_none(),
        "the note goes with the video, once that is gone"
    );
}

#[test]
fn a_video_with_one_sound_has_no_copy_for_sending() {
    let mut h = told(ClipInfoOwned { sounds: cut_list([ClipSound::Data]), ..saved(1) });
    assert!(is_off(&h, "Copy for sending"));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Copy for sending").hover();
    h.run_steps(60);
    h.get_by_label_contains("The video has no second sound");
}

#[test]
fn a_big_video_and_frames_left_out_are_told() {
    let h = told(ClipInfoOwned {
        bytes: Bytes::new(12_000_000),
        frames_missed: Count::new(18),
        state: ClipStateOwned::Ready(ClipEnd::Disk),
        ..saved(1)
    });
    h.get_by_label("Too big for a GitHub comment on the free plan (10 MB)");
    h.get_by_label_contains("18 of 900 frames left out");
    h.get_by_label("It ended because the disk is nearly full");
}

#[test]
fn a_video_that_failed_says_why() {
    let h = told(clip(1, ClipStateOwned::Failed { why: cut_text("the disk refused the file") }));
    h.get_by_label("Timeline: the disk refused the file");
    assert!(h.query_by_label("Play").is_none());
}

#[test]
fn a_film_of_an_agent_gets_a_quiet_line_for_a_while() {
    let mut h = told(saved(1));
    h.state_mut().clips = vec![Told { info: saved(2), by: Some("claude".to_owned()) }];
    h.run_steps(2);
    h.get_by_label("claude filmed Timeline, 0:42");
    assert!(h.query_by_label_contains("Video saved").is_none(), "no note over the window");
    // the harness steps a quarter of a second
    h.run_steps(60);
    assert!(h.query_by_label("claude filmed Timeline, 0:42").is_none());
}

#[test]
fn a_click_on_the_line_about_an_agents_film_shows_and_keeps_it() {
    let mut h = told(saved(1));
    h.state_mut().clips = vec![Told { info: saved(2), by: Some("claude".to_owned()) }];
    h.run_steps(2);
    h.get_by_label("claude filmed Timeline, 0:42").click();
    h.run_steps(4);
    assert_eq!(h.state().asked, [NoteAsk::Folder(ClipId(2))]);
}

#[test]
fn a_drawn_video_says_that_it_waits_and_that_a_stop_gives_it_up() {
    let mut h = told(clip(1, ClipStateOwned::Rendering(JobId(1))));
    h.state_mut().asking = vec![ClipId(1)];
    h.run_steps(2);
    h.get_by_label_contains("The video waits until you answer, and is given up at the last 1 GB");
}

#[test]
fn a_disk_that_runs_short_is_asked_about_once() {
    let question = "Less than 10 GB is left on the disk. Go on with the video?";
    let mut h = told(clip(1, ClipStateOwned::Filming));
    assert!(h.query_by_label(question).is_none());
    h.state_mut().asking = vec![ClipId(1)];
    h.run_steps(2);
    h.get_by_label(question);
    press(&mut h, "Go on");
    assert_eq!(h.state().asked, [NoteAsk::GoOn(ClipId(1))]);
    assert!(h.query_by_label(question).is_none(), "not again, though the clip still asks");

    h.state_mut().clips.push(Told { info: clip(2, ClipStateOwned::Filming), by: None });
    h.state_mut().asking = vec![ClipId(2)];
    h.run_steps(2);
    press(&mut h, "Stop");
    assert_eq!(h.state().asked.last(), Some(&NoteAsk::Stop(ClipId(2))));
}
