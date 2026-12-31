//! Pictures of the app (AI-33) and the areas the person draws around (PLAT-79) in the real app: what a picture of a tile
//! says, what the menu of a drawing offers, what goes on an agent's prompt, where the keyboard is then, and what waits
//! for an agent. The agents are shell scripts in a real pseudo terminal that ask for pastes in brackets, as the agents'
//! own programs do.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use sw_actors::{Connection, Joining};
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    ActorKind, AreaId, AreaOwned, Face, PictureAboutOwned, PictureRect, SelectionOwned, SessionTime, TargetOwned, TimeRange, cut_list,
};
use sw_api::sw_areas_api::Areas as _;
use sw_api::sw_picture_api::{PictureOwned, Pictures as _, SubjectOwned, TileInfoOwned};
use sw_api::sw_session_api::{Session as _, Threads as _};
use sw_api::sw_view_api::{LinkId, View as _};
use wire_weaver::{CallContext, ConnectionId};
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

/// The menu's entry while no agent works in the project.
const START: &str = "Start an agent";

/// The menu's entry that holds one for each of several agents.
const SEND: &str = "Send to agent";

/// What the outline of a drawing is called until something takes it.
const PICKED: &str = "Selection";

/// What the outline of an area that waits for an agent is called.
const WAITS: &str = "Waits for an agent";

/// The title of the toast about a selection no agent got.
const NOT_GIVEN: &str = "The selection was not given";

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

/// The menu's entry called `name`.
fn choice<'h>(h: &'h App, name: &'h str) -> egui_kittest::Node<'h> {
    let mut named = h.query_all_by_label(name);
    named
        .find(|node| node.accesskit_node().role() == Role::Button && node.accesskit_node().toggled().is_none())
        .expect("it is offered")
}

/// Starts an agent in the start page shown: it reads lines and says each it got. Its script lies in `folder`.
fn start(h: &mut App, folder: &Path) {
    let script = format!("printf '\\033[?2004h'\necho {READY}\nwhile read -r line; do echo \"got $line\"; done\n");
    let file = folder.join("reads.sh");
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
    h.run_steps(2);
}

/// The app with a sound lane on its timeline and `agents` agents, each in a tile of its own.
pub(crate) fn app(folder: &Path, agents: usize) -> (TestSession, App) {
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
pub(crate) fn lasso(h: &mut App, area: Rect) {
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
fn taken(h: &mut App, session: &TestSession, what: SubjectOwned) -> PictureOwned {
    let cx = CallContext::local();
    while_drawn(h, session.served().picture().take(&cx, what, FULL)).expect("it is on the screen")
}

/// What the lasso `link` keeps, as `view.linked` answers it.
fn kept(session: &TestSession, link: u32) -> PictureAboutOwned {
    let link = block_on(session.served().view().linked(&CallContext::local(), LinkId(link))).expect("the link is known");
    assert!(matches!(link.target, TargetOwned::Area { area: AreaId(1), at: None }), "{:?}", link.target);
    link.area.expect("an area says what lay under it").about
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

/// The lane of the hum and what is above it, up to the window's bars: more than a timeline's own selection.
fn beyond_lane(h: &App) -> Rect {
    let lane = lane(h);
    Rect::from_min_max(pos2(lane.left(), 6.0), lane.max)
}

/// Draws around the File button and waits for the menu.
fn lasso_file(h: &mut App) {
    let button = rail_button(h, "File").rect().expand(4.0);
    lasso(h, button);
    until(h, "the menu", |h| h.query_by_label("Copy picture").is_some());
    h.run_steps(3);
}

/// Has the menu start an agent, and waits for its tile's start page.
fn start_from_menu(h: &mut App) {
    choice(h, START).click();
    until(h, "the area waits", |h| h.query_by_label("Command line").is_some());
}

/// Closes every tile of agents, as its tab's cross does once the person agreed.
fn close_agents(h: &mut App) {
    h.state_mut().app_mut().shell_mut().retain(|widget, _| widget.typetag_name() != "AgentWidget");
}

/// Whether link 1 of the project shown leads anywhere.
fn is_given(session: &TestSession) -> bool {
    session.commands().link_card(session.commands().focused(), LinkId(1)).is_some()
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
    let picture = taken(&mut h, &session, SubjectOwned::Tile(timeline.tile));
    assert!(picture.png.starts_with(b"\x89PNG"), "a PNG file");
    assert!(picture.size.width > 100 && picture.size.height > 100, "{:?}", picture.size);
    let seen = &picture.about.timelines[0];
    let track = seen.tracks.iter().find(|track| track.name.as_str().starts_with("Sound")).expect("the hum's lane");
    assert!(seen.range.is_some(), "the time range");
    let lane = taken(&mut h, &session, SubjectOwned::Track(track.track[0].track));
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
    let name = session.commands().agents().seats()[0].name.clone();
    let area = beyond_lane(&h);
    lasso(&mut h, area);
    let entry = format!("Send to {name}");
    until(&mut h, "the menu", |h| h.query_by_label(&entry).is_some());
    assert!(!is_given(&session), "not given unasked");
    h.run_steps(3);
    choice(&h, &entry).click();
    until(&mut h, "the line on the prompt", |h| screens(h).contains("[sw:1 area on "));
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
    let picture = taken(&mut h, &session, SubjectOwned::Area(AreaId(1)));
    assert!(picture.png.starts_with(b"\x89PNG"), "its picture is kept");

    h.key_press(Key::Enter);
    until(&mut h, "the agent got it", |h| screens(h).contains("got "));
    assert!(
        session.commands().keeps_area(session.commands().focused(), LinkId(1)),
        "the lasso is kept for the answer"
    );
}

#[test]
fn the_person_picks_one_of_two_agents() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 2);
    lasso_file(&mut h);
    assert!(!screens(&h).contains("[sw:"), "no agent got it yet");
    let name = session.commands().agents().seats()[1].name.clone();
    h.get_by_label_contains(SEND).click();
    h.run_steps(4);
    choice(&h, &name).click();
    until(&mut h, "the line on its prompt", |h| screens(h).contains("[sw:1 area on "));
    assert!(h.query_by_label("Copy picture").is_none(), "the menu closed");
    until(&mut h, "the outline with its number", |h| h.query_by_label("sw:1").is_some());
    assert!(names(&kept(&session, 1)).contains(&"File"), "what lay under it: {:?}", names(&kept(&session, 1)));
    h.key_press(Key::Enter);
    until(&mut h, "the outline goes with the message", |h| h.query_by_label("sw:1").is_none());
}

/// Draws around `on` and gives that to agent `of`; what this agent reads there, and the pixels it gets.
pub(crate) fn give(h: &mut App, session: &TestSession, (on, of): (Rect, u32)) -> (AreaOwned, Vec<u8>) {
    let seats = session.commands().agents().seats();
    let seat = seats[of as usize].clone();
    lasso(h, on);
    until(h, "the menu", |h| h.query_by_label("Copy picture").is_some());
    h.run_steps(3);
    if let [only] = seats.as_slice() {
        // the entry names an agent alone in the project
        h.get_by_label(&format!("Send to {}", only.name)).click();
    } else {
        h.get_by_label_contains(SEND).click();
        h.run_steps(4);
        choice(h, &seat.name).click();
    }
    let (connection, commands) = (ConnectionId(of + 1), session.commands());
    let joining = Joining {
        name: "agent",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(connection.0), &joining, commands.now()).expect("the agent joins");
    commands.take_seat(connection, &seat).expect("its project is open");
    let cx = CallContext::local().with_connection(connection);
    until(h, "the area is given", |_| {
        block_on(session.served().areas().list(&cx)).is_ok_and(|areas| !areas.is_empty())
    });
    let area = block_on(session.served().areas().list(&cx)).expect("readable")[0].area;
    let picture = block_on(session.served().picture().take(&cx, SubjectOwned::Area(area), FULL)).expect("its own");
    let image = eframe::icon_data::from_png_bytes(&picture.png).expect("a PNG file");
    (block_on(session.served().areas().look(&cx, area)).expect("its own"), image.rgba)
}

/// Draws over the one terminal shown, whose text says [READY], and gives that to agent `of`; what this agent reads
/// there, with its number of colours.
fn over_terminal(h: &mut App, session: &TestSession, of: u32) -> (AreaOwned, usize) {
    let screen = h.get_by_label("Terminal").rect();
    let (area, pixels) = give(h, session, (screen.shrink(20.0), of));
    let colours: std::collections::HashSet<&[u8]> = pixels.chunks(4).collect();
    (area, colours.len())
}

#[test]
fn an_area_over_a_terminal_shows_it_to_its_own_agent_alone() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 2);
    // the terminal shown is that of the second, which started last; the tile of an agent that gets an area comes to the front
    let (area, colours) = over_terminal(&mut h, &session, 1);
    assert!(format!("{area:?}").contains(READY), "its own text: {area:?}");
    assert!(colours > 1, "its own terminal shows");
    let (area, colours) = over_terminal(&mut h, &session, 0);
    assert!(!format!("{area:?}").contains(READY), "no text of the other agent: {area:?}");
    assert!(area.widgets.is_empty(), "nor what its tile told: {:?}", area.widgets);
    assert_eq!(colours, 1, "all of it is blank");
}

#[test]
fn an_area_waits_for_the_agent_the_person_starts() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    lasso_file(&mut h);
    start_from_menu(&mut h);
    h.run_steps(60);
    assert!(!is_given(&session), "nobody is there to get it");
    // it asks for no pastes in brackets before a line came: its prompt is not ready
    let script =
        format!("echo early\nread -r first\nprintf '\\033[?2004h'\necho {READY}\nwhile read -r line; do echo \"got $line\"; done\n");
    let late = folder.path().join("late.sh");
    std::fs::write(&late, script).expect("the scratch folder takes it");
    run_script(&mut h, &late);
    until(&mut h, "the program runs", |h| screens(h).contains("early"));
    h.run_steps(60);
    assert!(!screens(&h).contains("[sw:"), "the prompt is not ready: {}", screens(&h));

    h.key_press(Key::Enter);
    until(&mut h, "the line on its prompt", |h| screens(h).contains("[sw:1 area on "));
    h.run_steps(30);
    assert!(screens(&h).contains(READY), "{}", screens(&h));
    assert!(!screens(&h).contains("got "), "Enter is the person's: {}", screens(&h));
    assert!(h.query_by_label(WAITS).is_none(), "it waits no more");
    assert!(names(&kept(&session, 1)).contains(&"File"), "what lay under it when it was drawn");
    assert!(h.query_all_by_label_contains(NOT_GIVEN).next().is_none(), "no toast");
}

#[test]
fn a_tile_closed_before_its_prompt_is_ready_gives_a_toast() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    lasso_file(&mut h);
    start_from_menu(&mut h);
    h.run_steps(10);
    assert!(h.query_all_by_label_contains(NOT_GIVEN).next().is_none(), "the tile is open");
    close_agents(&mut h);
    until(&mut h, "the toast", |h| h.query_all_by_label_contains(NOT_GIVEN).next().is_some());
    assert!(h.query_by_label(WAITS).is_none(), "it waits no more");
    assert!(!is_given(&session));
}

#[test]
fn the_person_stops_what_waits() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    lasso_file(&mut h);
    start_from_menu(&mut h);
    until(&mut h, "its outline", |h| h.query_by_label(WAITS).is_some());
    h.get_by_label(WAITS).click();
    until(&mut h, "its menu", |h| h.query_by_label("Stop waiting").is_some());
    h.get_by_label("Stop waiting").click();
    until(&mut h, "the outline goes", |h| h.query_by_label(WAITS).is_none());
    start(&mut h, folder.path());
    h.run_steps(60);
    assert!(!screens(&h).contains("[sw:"), "{}", screens(&h));
    assert!(!is_given(&session));
}

#[test]
fn esc_closes_the_menu_first_and_then_ends_the_selection() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h) = app(folder.path(), 0);
    lasso_file(&mut h);
    h.key_press(Key::Escape);
    until(&mut h, "the menu closes", |h| h.query_by_label("Copy picture").is_none());
    h.run_steps(3);
    assert!(h.query_by_label(PICKED).is_some(), "the selection stays");
    h.key_press(Key::Escape);
    until(&mut h, "the selection ends", |h| h.query_by_label(PICKED).is_none());
}

#[test]
fn a_selection_on_a_timeline_ends_the_area() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 0);
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    lasso_file(&mut h);
    h.key_press(Key::Escape);
    until(&mut h, "the menu closes", |h| h.query_by_label("Copy picture").is_none());
    h.run_steps(3);
    assert!(h.query_by_label(PICKED).is_some(), "the area is the selection");
    // by an agent's call: no press in this window ends the area
    let selection = SelectionOwned {
        items: cut_list([]),
        range: Some(TimeRange {
            start: SessionTime::new(Nanos::new(1_000_000)),
            end: SessionTime::new(Nanos::new(2_000_000)),
        }),
        tracks: cut_list([]),
    };
    while_drawn(&mut h, session.served().view().select(&CallContext::local(), selection)).expect("selected");
    until(&mut h, "one selection over all windows", |h| h.query_by_label(PICKED).is_none());
}

#[test]
fn a_comment_needs_a_project() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut h = app_on(on_files(folder.path()));
    lasso_file(&mut h);
    assert!(h.get_by_label("Comment").accesskit_node().is_disabled(), "nothing is open or recorded");
    assert!(!choice(&h, START).accesskit_node().is_disabled(), "an agent needs none");
}

#[test]
fn a_click_on_the_timeline_picks_the_time_of_a_comment() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h) = app(folder.path(), 0);
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    let at = lane(&h).center();
    lasso_file(&mut h);
    choice(&h, "Comment").click();
    until(&mut h, "the composer", |h| h.query_by_label("Pick on the timeline").is_some());
    h.get_by_label("Pick on the timeline").click();
    until(&mut h, "the timeline takes the click", |h| {
        h.query_all_by_label_contains(sw_timeline_ui::PICK_LABEL).next().is_some()
    });
    drag(&mut h, &[at]);
    until(&mut h, "one click picks one time", |h| {
        h.query_all_by_label_contains(sw_timeline_ui::PICK_LABEL).next().is_none()
    });
    until(&mut h, "the pin on the timeline", |h| {
        h.query_by_label_contains(sw_timeline_ui::PIN_LABEL).is_some()
    });
    h.run_steps(10);
    assert!(h.query_all_by_label_contains(sw_timeline_ui::PICK_LABEL).next().is_none(), "it is not armed again");
    choice(&h, "Cancel").click();
    until(&mut h, "the pin goes with the comment", |h| {
        h.query_by_label_contains(sw_timeline_ui::PIN_LABEL).is_none()
    });
}

#[test]
fn the_picture_goes_to_the_clipboard() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h) = app(folder.path(), 0);
    lasso_file(&mut h);
    choice(&h, "Copy picture").click();
    let is_copied = |command: &egui::OutputCommand| matches!(command, egui::OutputCommand::CopyImage(image) if image.resolution()[0] > 8);
    until(&mut h, "the picture on the clipboard", |h| {
        h.output().platform_output.commands.iter().any(is_copied)
    });
    assert!(h.query_by_label(PICKED).is_none(), "the selection is over");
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
    let whole = taken(&mut h, &session, SubjectOwned::Tile(table.tile));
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
    let entry = format!("Send to {}", session.commands().agents().seats()[0].name);
    until(&mut h, "the menu", |h| h.query_by_label(&entry).is_some());
    h.run_steps(3);
    choice(&h, &entry).click();
    until(&mut h, "the line on the prompt", |_| is_given(&session));
    let about = kept(&session, 1);
    assert!(about.widgets.iter().any(|widget| widget.value.as_str() == text), "{text}: {:?}", about.widgets);
    assert!(about.title.as_str().contains("Table of"), "{}", about.title.as_str());
}

/// The card of a comment on a tile brings the tile back once it is closed (TL-364).
/// Brings the timeline to the front by its tab, which comes after the page's entry of the same name.
fn show_timeline(h: &mut App) {
    h.query_all_by_label("Timeline").last().expect("its tab").click();
    h.run_steps(3);
}

#[test]
fn a_comment_on_a_table_opens_it_again() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let output = crate::analysis::bursts(&session, folder.path());
    let mut h = app_on(session.clone());
    crate::project_layout::open_table(&session, output);
    let has_table = |h: &App| h.query_by_label("Sort by start").is_some();
    until(&mut h, "the table reads its track", has_table);
    let tiles = tiles(&mut h, &session);
    let table = tiles
        .iter()
        .find(|tile| tile.is_shown && tile.title.as_str().contains("Table of"))
        .expect("it shows");
    let title = table.title.as_str().to_owned();
    let at = h.get_by_label("Sort by start").rect();
    lasso(&mut h, at);
    until(&mut h, "the menu", |h| h.query_by_label("Comment").is_some());
    h.run_steps(3);
    choice(&h, "Comment").click();
    until(&mut h, "the composer", |h| h.query_by_label_contains("Comment at ").is_some());
    h.event(Event::Text("a long burst".to_owned()));
    h.run_steps(3);
    h.get_by_label_contains("Comment at ").click();
    let threads = || {
        let caller = session.commands().caller();
        block_on(caller.session().threads().list(&caller.cx(), Default::default(), None, 50))
            .expect("readable")
            .threads
            .into_inner()
    };
    until(&mut h, "the comment", |_| !threads().is_empty());
    show_timeline(&mut h);
    until(&mut h, "its mark", |h| h.query_by_label("comment a long burst").is_some());
    h.get_by_label("comment a long burst").click();
    let on = format!("On {title}");
    until(&mut h, "its card names the open tile", |h| h.query_by_label(&on).is_some());

    h.state_mut()
        .app_mut()
        .shell_mut()
        .retain(|widget, _| !widget.widget_text().text().contains("Table of"));
    let again = format!("Open {title} again");
    until(&mut h, "the tile is closed", |h| h.query_by_label(&again).is_some() && !has_table(h));
    h.get_by_label(&again).click();
    until(&mut h, "the table is back", has_table);
    show_timeline(&mut h);
    until(&mut h, "the card knows it", |h| h.query_by_label(&on).is_some());
}
