//! The film tool: what a click, a drag and Esc do, and the microphone that is off until it is switched on.

use crate::{App, is_off, press, window};
use egui::accesskit::{Role, Toggled};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Ui, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api::sw_api_types::TileNumber;
use sw_api::sw_picture_api::SubjectOwned;
use sw_video_ui::{Aimed, Chosen, Target, ToolMenu, aim, choices, how};

const TILE: SubjectOwned = SubjectOwned::Tile(TileNumber(3));

/// A window with one tile, a button over all of it under the tool.
struct Window {
    app: App,
    menu: Option<ToolMenu>,
    aimed: Vec<Aimed>,
    /// The clicks the tile got.
    clicks: u32,
    films_window: u32,
    /// Why the whole window cannot be filmed.
    off: Option<&'static str>,
}

fn draw(s: &mut Window, ui: &mut Ui) {
    s.clicks += u32::from(ui.add(egui::Button::new("In the tile").min_size(ui.available_size())).clicked());
    let ctx = ui.ctx().clone();
    let Some(menu) = &mut s.menu else { return };
    let tile = Rect::from_min_max(pos2(0.0, 300.0), pos2(400.0, 600.0));
    let targets = [Target { of: TILE, hit: tile, lit: tile, name: "Timeline".to_owned() }];
    s.aimed.extend(aim(&ctx, &targets));
    s.films_window += u32::from(menu.show(&ctx, &s.app.ears(), (None, s.off)));
}

fn opened(off: Option<&'static str>) -> Harness<'static, Window> {
    let make = |app| Window {
        app,
        menu: None,
        aimed: Vec::new(),
        clicks: 0,
        films_window: 0,
        off,
    };
    let mut h = window(vec2(800.0, 600.0), make, draw);
    open(&mut h);
    h
}

/// The tool is taken.
fn open(h: &mut Harness<'_, Window>) {
    let menu = ToolMenu::new(&h.ctx);
    h.state_mut().menu = Some(menu);
    h.run_steps(3);
}

fn button(h: &mut Harness<'_, Window>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn drag(h: &mut Harness<'_, Window>, line: &[Pos2]) {
    let (Some(first), Some(last)) = (line.first(), line.last()) else {
        return;
    };
    h.event(Event::PointerMoved(*first));
    h.step();
    button(h, *first, true);
    for at in line {
        h.event(Event::PointerMoved(*at));
        h.step();
    }
    button(h, *last, false);
}

fn microphone(h: &Harness<'_, Window>) -> Option<Toggled> {
    h.get_by_role_and_label(Role::CheckBox, "Microphone").accesskit_node().toggled()
}

fn switch(h: &mut Harness<'_, Window>) {
    h.get_by_role_and_label(Role::CheckBox, "Microphone").click();
    h.run_steps(5);
}

#[test]
fn a_click_takes_the_tile_and_presses_nothing_in_it() {
    let mut h = opened(None);
    drag(&mut h, &[pos2(200.0, 450.0)]);
    assert_eq!(h.state().aimed, [Aimed::Target(TILE)]);
    assert_eq!(h.state().clicks, 0, "the button in the tile was not pressed");
}

#[test]
fn a_click_beside_every_tile_gives_the_tool_back() {
    let mut h = opened(None);
    drag(&mut h, &[pos2(600.0, 500.0)]);
    assert_eq!(h.state().aimed, [Aimed::Back]);
}

#[test]
fn a_drag_takes_an_area() {
    let mut h = opened(None);
    drag(&mut h, &[pos2(100.0, 400.0), pos2(150.0, 450.0), pos2(300.0, 500.0)]);
    let [Aimed::Area(outline)] = h.state().aimed.as_slice() else {
        panic!("one area: {:?}", h.state().aimed);
    };
    assert_eq!(outline.bounds(), Rect::from_min_max(pos2(100.0, 400.0), pos2(300.0, 500.0)));
}

#[test]
fn escape_gives_the_tool_back() {
    let mut h = opened(None);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().aimed, [Aimed::Back]);
}

#[test]
fn the_microphone_is_off_again_when_the_menu_opens_a_second_time() {
    let mut h = opened(None);
    assert_eq!(microphone(&h), Some(Toggled::False));
    assert_eq!(h.state().app.voices.opened(), 0, "nothing listens before the switch");
    switch(&mut h);
    assert_eq!(microphone(&h), Some(Toggled::True));
    assert_eq!(h.state().app.voices.opened(), 1);

    h.state_mut().menu = None;
    h.run_steps(2);
    open(&mut h);
    assert_eq!(microphone(&h), Some(Toggled::False));
    assert_eq!(h.state().app.voices.opened(), 1, "the menu alone opens no card");
    let chosen = h.state_mut().menu.as_mut().and_then(|menu| menu.voice().ok().flatten());
    assert!(chosen.is_none(), "a film begun now has no voice");
}

#[test]
fn the_card_picked_last_is_the_first_one_the_next_time() {
    let mut h = opened(None);
    switch(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "Microphone card").click();
    h.run_steps(3);
    h.get_by_label("Headset").click();
    h.run_steps(5);
    assert_eq!(h.state().app.voices.opened(), 2, "the first card, then the other");
    assert_eq!(choices(&h.ctx).card.as_deref(), Some("sound:b"));

    h.state_mut().menu = None;
    h.run_steps(2);
    open(&mut h);
    switch(&mut h);
    let taken = h.state_mut().menu.as_mut().map(ToolMenu::voice);
    let Some(Ok(Some(Chosen { card, voice }))) = taken else {
        panic!("the microphone is on");
    };
    assert_eq!(card, "sound:b");
    assert!(voice.is_some(), "the film takes the card over while it is open");
}

#[test]
fn the_whole_window_is_filmed_from_the_menu_unless_a_voice_is_on() {
    let mut h = opened(None);
    press(&mut h, "This window");
    assert_eq!(h.state().films_window, 1);
    switch(&mut h);
    assert!(is_off(&h, "This window"));
    h.get_by_role_and_label(Role::Button, "This window").hover();
    h.run_steps(60);
    h.get_by_label_contains("A video with your voice shows a tile, a lane or an area");
}

#[test]
fn a_window_that_cannot_be_filmed_says_why() {
    let mut h = opened(Some("This window shows tiles of a project alone"));
    assert!(is_off(&h, "This window"));
    h.get_by_role_and_label(Role::Button, "This window").hover();
    h.run_steps(60);
    h.get_by_label_contains("This window shows tiles of a project alone");
}

#[test]
fn what_the_menu_says_is_how_the_film_is_made() {
    let mut h = opened(None);
    h.get_by_label("60 frames a second").click();
    h.run_steps(2);
    for name in ["Show the pointer", "With the sound that plays"] {
        h.get_by_role_and_label(Role::CheckBox, name).click();
        h.run_steps(2);
    }
    let how = how(&h.ctx);
    assert_eq!((how.rate.get(), how.pointer, how.sound, how.longest), (60, false, false, None));
    assert_eq!(how.fault(), None);
}
