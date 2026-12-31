//! The menu beside a drawing: where it stands, what each entry answers, what closes it and what it says of an entry that is
//! off.

use egui::{Key, Rect, Ui, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_agent::TileId;
use sw_areas_ui::menu::{self, Choice, MenuEnd, Offer};

use crate::click;

/// What the menu is about.
const HEAD: &str = "Lasso over the I2C lane";
/// The window's text field.
const FIELD: &str = "Notes";
/// The reason a comment is off.
const NO_PROJECT: &str = "Open or record a project first: a comment is saved in it";

struct Window {
    offer: Offer,
    drawing: Rect,
    is_open: bool,
    ends: Vec<MenuEnd>,
    text: String,
}

fn offer(agents: &[(u64, &str)]) -> Offer {
    Offer {
        agents: Ok(agents.iter().map(|(tile, name)| (TileId(*tile), (*name).to_owned())).collect()),
        comment: Ok(()),
        report: Ok(()),
        picture: Ok(()),
        video: Ok(()),
        link: Ok(()),
        link_here: Ok(()),
    }
}

fn draw(ui: &mut Ui, s: &mut Window) {
    let label = ui.label(FIELD);
    ui.text_edit_singleline(&mut s.text).labelled_by(label.id);
    if s.is_open
        && let Some(end) = menu::beside(ui.ctx(), s.drawing, HEAD, &s.offer)
    {
        s.is_open = false;
        s.ends.push(end);
    }
}

/// A window with the keyboard in its text field, then the menu open beside a drawing.
fn window(offer: Offer) -> Harness<'static, Window> {
    let state = Window {
        offer,
        drawing: Rect::from_min_size(pos2(80.0, 80.0), vec2(120.0, 90.0)),
        is_open: false,
        ends: Vec::new(),
        text: String::new(),
    };
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(600.0, 400.0))
        .build_ui_state(draw, state);
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, FIELD).focus();
    h.run_steps(2);
    h.state_mut().is_open = true;
    h.run_steps(4);
    h
}

fn is_field_focused(h: &Harness<'_, Window>) -> bool {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, FIELD).accesskit_node().is_focused()
}

#[test]
fn it_stands_beside_the_drawing_and_does_not_cover_it() {
    let h = window(offer(&[(1, "Claude")]));
    assert!(h.query_by_label(HEAD).is_some(), "it says what it is about");
    for label in ["Comment", "Send to Claude", "Prepare a bug report", "Copy picture", "Record video"] {
        let entry = h.get_by_label(label).rect();
        assert!(!entry.intersects(h.state().drawing), "{label} at {entry:?} covers the drawing");
        assert!(h.ctx.content_rect().contains_rect(entry), "{label} at {entry:?} is in the window");
    }
}

#[test]
fn each_entry_answers_with_its_choice() {
    let entries = [
        ("Comment", Choice::Comment),
        ("Send to Claude", Choice::Give(TileId(1))),
        ("Prepare a bug report", Choice::Report),
        ("Copy picture", Choice::CopyPicture),
        ("Record video", Choice::RecordVideo),
    ];
    for (label, choice) in entries {
        let mut h = window(offer(&[(1, "Claude")]));
        h.get_by_label(label).click();
        h.run_steps(3);
        assert_eq!(h.state().ends, [MenuEnd::Chosen(choice)], "{label}");
    }
    let mut h = window(offer(&[]));
    h.get_by_label("Start an agent").click();
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Chosen(Choice::StartAgent)]);
}

#[test]
fn several_agents_are_in_a_submenu() {
    let mut h = window(offer(&[(1, "Claude"), (2, "Codex")]));
    assert!(h.query_by_label("Codex").is_none(), "the names show once it is opened");
    h.get_by_label("Send to agent").click();
    h.run_steps(4);
    h.get_by_label("Codex").click();
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Chosen(Choice::Give(TileId(2)))]);
}

#[test]
fn a_link_is_copied_from_its_submenu_and_says_why_it_has_no_path() {
    let why = "A browser does not tell where a file lies";
    let mut h = window(Offer { link_here: Err(why.to_owned()), ..offer(&[]) });
    h.get_by_label("Copy link").click();
    h.run_steps(4);
    assert!(h.get_by_label("With the path on this PC").accesskit_node().is_disabled());
    h.get_by_label("Without the path").click();
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Chosen(Choice::CopyLink)]);
}

#[test]
fn esc_closes_the_submenu_first_then_the_menu() {
    let mut h = window(offer(&[(1, "Claude"), (2, "Codex")]));
    h.get_by_label("Send to agent").click();
    h.run_steps(4);
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("Codex").is_none(), "the submenu closed");
    assert_eq!(h.state().ends, [], "the menu stays");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Closed]);
}

#[test]
fn it_takes_the_keyboard_and_gives_it_back() {
    let mut h = window(offer(&[(1, "Claude")]));
    assert!(h.get_by_label("Comment").accesskit_node().is_focused(), "the first entry has it");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Closed]);
    assert!(is_field_focused(&h), "the field has it again");

    let mut h = window(offer(&[(1, "Claude")]));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().ends, [MenuEnd::Chosen(Choice::Give(TileId(1)))], "the arrows go through the entries");
}

#[test]
fn a_click_elsewhere_closes_it() {
    let mut h = window(offer(&[(1, "Claude")]));
    click(&mut h, pos2(560.0, 380.0));
    h.run_steps(2);
    assert_eq!(h.state().ends, [MenuEnd::Closed]);
}

#[test]
fn an_entry_that_is_off_stays_does_nothing_and_says_why() {
    let why = NO_PROJECT.to_owned();
    let mut h = window(Offer { comment: Err(why), ..offer(&[]) });
    let comment = h.get_by_label("Comment");
    assert!(comment.accesskit_node().is_disabled());
    let at = comment.rect().center();
    assert!(
        h.get_by_label("Start an agent").accesskit_node().is_focused(),
        "the first that can be used has the keyboard"
    );
    click(&mut h, at);
    h.run_steps(2);
    assert_eq!(h.state().ends, [], "a click on it neither chooses nor closes");
    // the card opens once the pointer rests on it
    h.get_by_label("Comment").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains(NO_PROJECT).is_some(), "its card says why");
}

#[test]
fn a_browser_keeps_record_video_and_says_why_it_is_off() {
    let why = "Only the desktop app makes videos";
    let mut h = window(Offer { video: Err(why.to_owned()), ..offer(&[]) });
    assert!(h.get_by_label("Record video").accesskit_node().is_disabled());
    h.get_by_label("Record video").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains(why).is_some(), "its card says why");
}
