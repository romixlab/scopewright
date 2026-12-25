//! Pictures of the app (AI-33) and the lasso (AI-34) in the real app: what a picture of a tile says, what the person's
//! lasso puts on an agent's prompt, and where the keyboard is then. The agents are shell scripts in a real pseudo
//! terminal that ask for pastes in brackets, as the agents' own programs do.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{LassoId, PictureAboutOwned, PictureRect, SessionTime, TargetOwned};
use sw_api::sw_picture_api::{PictureOwned, Pictures as _, Subject, TileInfoOwned};
use sw_api::sw_view_api::{LinkId, View as _};
use wire_weaver::CallContext;
use ww_si::{Nanos, Percent};

use crate::keep::{until, while_drawn};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::tabs::{SOUND_LANE, hum};
use crate::ui::{Settled, app_on, rail_button};

pub(crate) type App = Harness<'static, Settled>;

const FULL: Percent<u8> = Percent::new(100);

/// What an agent's script says once it reads its prompt.
const READY: &str = "ready";

/// The words of the chooser.
const NO_AGENT: &str = "No agent works in this project";

/// What the terminals show, without the line breaks of a narrow tile.
pub(crate) fn screens(h: &App) -> String {
    let screens = h.query_all_by_label("Terminal").filter_map(|screen| screen.accesskit_node().value());
    screens.collect::<String>().replace('\n', "")
}

/// The button that starts the command line; an agent's tab may have the same name.
fn command(h: &App) -> egui_kittest::Node<'_> {
    let mut named = h.query_all_by_label("Command");
    named
        .find(|node| node.accesskit_node().role() == Role::Button && node.accesskit_node().toggled().is_none())
        .expect("the start page")
}

/// The chooser's button of the agent `name`.
fn choice<'h>(h: &'h App, name: &'h str) -> egui_kittest::Node<'h> {
    let mut named = h.query_all_by_label(name);
    named
        .find(|node| node.accesskit_node().role() == Role::Button && node.accesskit_node().toggled().is_none())
        .expect("it is offered")
}

/// Starts an agent in the start page shown: it reads lines and says each it got. Its script lies in `folder`.
fn start(h: &mut App, folder: &Path) {
    let file = folder.join("reads.sh");
    let script = format!("printf '\\033[?2004h'\necho {READY}\nwhile read -r line; do echo \"got $line\"; done\n");
    std::fs::write(&file, script).expect("the scratch folder takes it");
    run_script(h, &file);
    until(h, "the script reads", |h| screens(h).contains(READY));
}

/// Starts the shell script `file` as the agent of the start page shown.
pub(crate) fn run_script(h: &mut App, file: &Path) {
    until(h, "the start page looked at this PC", |h| {
        h.query_by_label("Command line").is_some() && h.query_all_by_label_contains("looking for the programs").next().is_none()
    });
    h.get_by_label("Command line").focus();
    h.run_steps(2);
    h.get_by_label("Command line").type_text(&format!("/bin/sh '{}'", file.display()));
    h.run_steps(2);
    command(h).scroll_to_me();
    h.run_steps(4);
    command(h).click();
}

/// The app with a sound lane on its timeline and `agents` agents, each in a tile of its own.
fn app(folder: &Path, agents: usize) -> (TestSession, App) {
    let session = on_files(folder);
    hum(&session, &folder.join("hum.wav"), SessionTime::new(Nanos::new(0)));
    let mut h = app_on(session.clone());
    for _ in 0..agents {
        h.state_mut().app_mut().shell_mut().open_widget(Box::new(AgentWidget::default()));
        h.run_steps(4);
        start(&mut h, folder);
    }
    assert_eq!(session.commands().agents().seats().len(), agents, "each runs");
    (session, h)
}

/// Draws the line `line` with the pointer, pressed all the way.
fn drag(h: &mut App, line: &[Pos2]) {
    let (first, last) = (line[0], line[line.len() - 1]);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(Event::PointerMoved(first));
    h.step();
    h.event(button(first, true));
    h.step();
    for at in line {
        h.event(Event::PointerMoved(*at));
        h.step();
    }
    h.event(button(last, false));
    h.step();
}

/// The person presses the lasso's key and draws around `area`.
fn lasso(h: &mut App, area: Rect) {
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::L);
    h.run_steps(2);
    assert!(ve_picture::armed_tool(&h.ctx).is_some(), "the key arms it");
    drag(
        h,
        &[
            area.left_top(),
            area.right_top(),
            area.right_bottom(),
            area.left_bottom(),
            area.left_top(),
        ],
    );
}

/// The open tiles as the person's own call lists them.
fn tiles(h: &mut App, session: &TestSession) -> Vec<TileInfoOwned> {
    let cx = CallContext::local();
    while_drawn(h, session.served().picture().tiles(&cx))
        .expect("the app answers")
        .iter()
        .cloned()
        .collect()
}

/// The person's picture of `what`.
fn taken(h: &mut App, session: &TestSession, what: Subject) -> PictureOwned {
    let cx = CallContext::local();
    while_drawn(h, session.served().picture().take(&cx, what, FULL)).expect("it is on the screen")
}

/// What the lasso `link` keeps, as `view.linked` answers it.
fn kept(session: &TestSession, link: u32) -> PictureAboutOwned {
    let link = block_on(session.served().view().linked(&CallContext::local(), LinkId(link))).expect("the link is known");
    assert!(matches!(link.target, TargetOwned::Lasso(LassoId(_))), "{:?}", link.target);
    link.lasso.expect("a lasso says what lay under it")
}

/// Names of the widgets `about` tells.
fn names(about: &PictureAboutOwned) -> Vec<&str> {
    about.widgets.iter().map(|widget| widget.name.as_str()).collect()
}

/// The lane of the hum, right of its head.
fn lane(h: &App) -> Rect {
    let head = h.get_by_label(SOUND_LANE).rect();
    Rect::from_min_max(pos2(head.right() + 150.0, head.top()), pos2(head.right() + 350.0, head.bottom() + 20.0))
}

#[test]
fn a_picture_of_the_timeline_says_its_lanes() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    let tiles = tiles(&mut h, &session);
    let timeline = tiles
        .iter()
        .find(|tile| tile.is_shown && tile.title.as_str().contains("Timeline"))
        .expect("it is open");
    let picture = taken(&mut h, &session, Subject::Tile(timeline.tile));
    assert!(picture.png.starts_with(b"\x89PNG"), "a PNG file");
    assert!(picture.size.width > 100 && picture.size.height > 100, "{:?}", picture.size);
    let seen = &picture.about.timelines[0];
    let track = seen.tracks.iter().find(|track| track.name.as_str().starts_with("Sound")).expect("the hum's lane");
    assert!(seen.range.is_some(), "the time range");
    let lane = taken(&mut h, &session, Subject::Track(track.track[0].track));
    assert!(lane.size.height < picture.size.height, "the lane alone");
    assert_eq!(h.state().app().shell().widgets().count(), tiles.len(), "no tile opened or closed for it");
}

#[test]
fn a_lasso_goes_to_the_one_agent_and_the_person_types_on() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 1);
    // the agent opened in front of the timeline, in the same tile
    let mut tabs = h.query_all_by_label_contains("Timeline");
    tabs.find(|node| node.accesskit_node().toggled().is_some() && node.rect().top() < 70.0 && node.rect().left() > 50.0)
        .expect("its tab")
        .click();
    drop(tabs);
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    let area = lane(&h);
    lasso(&mut h, area);
    until(&mut h, "the line on the prompt", |h| screens(h).contains("[sw:1 lasso on "));
    until(&mut h, "the keyboard at the terminal", |h| {
        h.query_by_label("Terminal").is_some_and(|screen| screen.accesskit_node().is_focused())
    });
    assert!(!screens(&h).contains("got "), "nothing is sent: {}", screens(&h));

    h.event(Event::Text("why?".to_owned()));
    until(&mut h, "the question on the prompt", |h| screens(h).contains("why?"));
    let about = kept(&session, 1);
    let tracks: Vec<&str> = about
        .timelines
        .iter()
        .flat_map(|seen| seen.tracks.iter())
        .map(|track| track.name.as_str())
        .collect();
    assert_eq!(tracks, ["Sound"], "what lay under it");
    let picture = taken(&mut h, &session, Subject::Lasso(LinkId(1)));
    assert!(picture.png.starts_with(b"\x89PNG"), "its picture is kept");

    h.key_press(Key::Enter);
    until(&mut h, "the agent got it", |h| screens(h).contains("got "));
    assert!(
        session.commands().keeps_lasso(session.commands().focused(), LinkId(1)),
        "the lasso is kept for the answer"
    );
}

#[test]
fn the_person_picks_one_of_two_agents() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 2);
    let button = rail_button(&h, "File").rect().expand(4.0);
    lasso(&mut h, button);
    until(&mut h, "the chooser", |h| h.query_by_label("Give the lasso to").is_some());
    assert!(!screens(&h).contains("[sw:"), "no agent got it yet");
    let name = session.commands().agents().seats()[1].name.clone();
    h.run_steps(3);
    choice(&h, &name).click();
    h.run_steps(20);
    until(&mut h, "the line on its prompt", |h| screens(h).contains("[sw:1 lasso on "));
    assert!(h.query_by_label("Give the lasso to").is_none(), "the chooser closed");
    until(&mut h, "the outline with its number", |h| h.query_by_label("sw:1").is_some());
    assert!(names(&kept(&session, 1)).contains(&"File"), "what lay under it: {:?}", names(&kept(&session, 1)));
    h.key_press(Key::Enter);
    until(&mut h, "the outline goes with the message", |h| h.query_by_label("sw:1").is_none());
}

#[test]
fn a_lasso_waits_for_an_agent_and_esc_ends_it() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    let area = lane(&h);
    lasso(&mut h, area);
    until(&mut h, "the chooser", |h| h.query_by_label(NO_AGENT).is_some());
    h.key_press(Key::Escape);
    until(&mut h, "Esc closes it", |h| h.query_by_label(NO_AGENT).is_none());

    let area = lane(&h);
    lasso(&mut h, area);
    until(&mut h, "the chooser again", |h| h.query_by_label(NO_AGENT).is_some());
    h.get_by_label("Open an agent").click();
    h.run_steps(4);
    start(&mut h, folder.path());
    until(&mut h, "the new agent is offered", |h| h.query_by_label("Give the lasso to").is_some());
    // the question centres itself by its last size: with other words it moves once more
    h.step();
    assert_eq!(
        session.commands().link_card(session.commands().focused(), LinkId(1)).map(|card| card.link.name),
        None,
        "not given unasked"
    );
    let name = session.commands().agents().seats()[0].name.clone();
    choice(&h, &name).click();
    until(&mut h, "the line on its prompt", |h| screens(h).contains("[sw:1 lasso on "));
}

#[test]
fn a_lasso_over_a_table_keeps_its_rows() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let output = crate::analysis::bursts(&session, folder.path());
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(AgentWidget::default()));
    h.run_steps(4);
    start(&mut h, folder.path());
    crate::project_layout::open_table(&session, output);
    until(&mut h, "the table reads its track", |h| {
        h.query_by_label_contains(crate::project_layout::READ_TABLE).is_some()
    });
    let tiles = tiles(&mut h, &session);
    let table = tiles
        .iter()
        .find(|tile| tile.is_shown && tile.title.as_str().contains("Table of"))
        .expect("it shows");
    let whole = taken(&mut h, &session, Subject::Tile(table.tile));
    // below the head, right of the edge: a text of a row
    let head = whole
        .about
        .widgets
        .iter()
        .find(|widget| widget.name.as_str() == "Sort by start")
        .expect("the table's head");
    let is_row = |rect: &PictureRect| rect.y > head.rect.y + head.rect.height && rect.width > 0;
    let row = whole
        .about
        .widgets
        .iter()
        .find(|widget| !widget.value.is_empty() && is_row(&widget.rect))
        .expect("a row");
    let text = row.value.as_str().to_owned();
    let cell = h.query_all_by_value(&text).next().expect("the cell").rect();
    lasso(&mut h, cell);
    until(&mut h, "the line on the prompt", |_| {
        session.commands().link_card(session.commands().focused(), LinkId(1)).is_some()
    });
    let about = kept(&session, 1);
    assert!(about.widgets.iter().any(|widget| widget.value.as_str() == text), "{text}: {:?}", about.widgets);
    assert!(about.title.as_str().contains("Table of"), "{}", about.title.as_str());
}
