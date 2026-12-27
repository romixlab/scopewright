//! A film that runs: its chips, and the line around its subject, which is on no film.

use crate::{clip, press, window};
use egui::{Color32, Rect, Ui, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_api::sw_picture_api::video::{ClipId, ClipSpan, ClipStateOwned};
use sw_video_ui::{ChipAsk, Filmed, Running, VoiceHeard, chip, outline};
use ww_si::{Bytes, Percent};

/// Where the filmed tile is.
const SUBJECT: Rect = Rect { min: pos2(200.0, 100.0), max: pos2(400.0, 250.0) };

struct Window {
    films: Vec<Running>,
    filmed: Vec<Filmed>,
    asked: Vec<ChipAsk>,
}

fn draw(s: &mut Window, ui: &mut Ui) {
    ui.painter().rect_filled(SUBJECT, 0.0, Color32::DARK_GREEN);
    for film in &s.films {
        // a chip takes the room it is given, as a slot of the bottom bar
        ui.allocate_ui(vec2(400.0, 24.0), |ui| s.asked.extend(chip(ui, film)));
    }
    for filmed in &s.filmed {
        outline(ui.ctx(), filmed);
    }
}

fn running(films: Vec<Running>) -> Harness<'static, Window> {
    window(vec2(800.0, 400.0), |_| Window { films, filmed: Vec::new(), asked: Vec::new() }, draw)
}

fn film(number: u32, by: Option<&str>) -> Running {
    let mut info = clip(number, ClipStateOwned::Filming);
    info.length = ClipSpan::new(12_300_000_000);
    info.bytes = Bytes::new(3_400_000);
    Running::of(&info, by.map(str::to_owned)).expect("it runs")
}

#[test]
fn each_film_has_a_chip_that_stops_it() {
    let theirs = Running { title: "XY".to_owned(), ..film(2, Some("claude")) };
    let mut h = running(vec![film(1, None), theirs]);
    h.get_by_label("Video 0:12, 3.4 MB");
    h.get_by_label("claude films XY, 0:12");
    press(&mut h, "Stop the video of XY");
    assert_eq!(h.state().asked, [ChipAsk::Stop(ClipId(2))]);
}

/// In the least room of a narrow bar: the words are cut, and what stops the film and mutes the voice works.
#[test]
fn a_chip_in_little_room_keeps_its_buttons() {
    let voice = VoiceHeard { level: Percent::new(40), is_muted: false, is_gone: false };
    let films = vec![film(1, None), Running { voice: Some(voice), ..film(2, Some("claude")) }];
    for (at, film) in films.iter().enumerate() {
        let film = film.clone();
        let least = sw_video_ui::chips_least(std::slice::from_ref(&film));
        let asked: Vec<ChipAsk> = Vec::new();
        let draw = move |asked: &mut Vec<ChipAsk>, ui: &mut Ui| {
            let room = ui.allocate_ui(vec2(least, 24.0), |ui| asked.extend(chip(ui, &film)));
            assert!(room.response.rect.width() <= least + 0.5, "{} in {least}", room.response.rect.width());
        };
        let mut h = window(vec2(800.0, 400.0), |_| asked, draw);
        press(&mut h, "Stop the video of Timeline");
        assert_eq!(h.state().last(), Some(&ChipAsk::Stop(ClipId(1 + u32::try_from(at).expect("two")))));
        if at == 1 {
            press(&mut h, "Mute your voice");
            assert_eq!(h.state().last(), Some(&ChipAsk::Mute(ClipId(2), true)));
        }
    }
}

#[test]
fn a_film_that_is_over_has_no_chip() {
    assert_eq!(Running::of(&crate::saved(1), None), None);
}

#[test]
fn a_paused_film_says_why() {
    let h = running(vec![Running { is_paused: true, ..film(1, None) }]);
    h.get_by_label("Paused: Timeline is not shown");
}

#[test]
fn a_click_on_the_microphone_mutes_the_voice_and_another_brings_it_back() {
    let voice = VoiceHeard { level: Percent::new(40), is_muted: false, is_gone: false };
    let mut h = running(vec![Running { voice: Some(voice), ..film(1, None) }]);
    h.get_by_label("Level of Your voice");
    press(&mut h, "Mute your voice");
    h.state_mut().films = vec![Running {
        voice: Some(VoiceHeard { is_muted: true, ..voice }),
        ..film(1, None)
    }];
    h.run_steps(2);
    press(&mut h, "Let your voice be heard");
    assert_eq!(h.state().asked, [ChipAsk::Mute(ClipId(1), true), ChipAsk::Mute(ClipId(1), false)]);
}

#[test]
fn a_microphone_that_went_away_is_told() {
    let voice = VoiceHeard { level: Percent::new(0), is_muted: false, is_gone: true };
    let h = running(vec![Running { voice: Some(voice), ..film(1, None) }]);
    h.get_by_label("No microphone");
    assert!(crate::is_off(&h, "Mute your voice"));
}

/// The pixels of `rect` in the window as it is now.
fn pixels(h: &mut Harness<'_, Window>, rect: Rect) -> Vec<[u8; 4]> {
    let image = h.render().expect("a picture of the window");
    let [left, top, right, bottom] = [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|at| at as u32);
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .map(|(x, y)| image.get_pixel(x, y).0)
        .collect()
}

#[test]
fn the_line_around_the_subject_is_on_no_pixel_of_its_film() {
    let mut h = running(vec![film(1, None)]);
    let around = SUBJECT.expand(10.0);
    let before = (pixels(&mut h, SUBJECT), pixels(&mut h, around));
    h.state_mut().filmed = vec![Filmed { clip: ClipId(1), place: SUBJECT, is_window: false }];
    h.run_steps(3);
    assert_eq!(pixels(&mut h, SUBJECT), before.0, "the film shows the subject alone, to its last pixel");
    let line = pixels(&mut h, around);
    assert_ne!(line, before.1, "the line is beside it");

    h.get_by_label("Video 0:12, 3.4 MB").hover();
    h.run_steps(3);
    assert_ne!(pixels(&mut h, around), line, "its chip lights it");
    assert_eq!(pixels(&mut h, SUBJECT), before.0, "lit, it is still beside the subject");
}

#[test]
fn a_film_of_the_whole_window_has_no_line() {
    let mut h = running(vec![film(1, None)]);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 400.0));
    let before = pixels(&mut h, whole);
    h.state_mut().filmed = vec![Filmed { clip: ClipId(1), place: whole, is_window: true }];
    h.run_steps(3);
    assert_eq!(pixels(&mut h, whole), before);
}
