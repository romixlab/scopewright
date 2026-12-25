//! An agent's link in the real app (AI-28): a plain click on its chip, in a terminal whose program takes the mouse, moves
//! the playhead and brings the timeline to the front. The agent is a shell script in a real pseudo terminal.

use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, TargetOwned};
use sw_api::sw_view_api::View as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

use crate::keep::until;
use crate::lasso::{App, run_script, screens};
use crate::project_layout::on_files;
use crate::tabs::{SOUND_LANE, hum};
use crate::ui::app_on;

/// The moment the link leads to, in the hum.
const MOMENT: Nanos<i64> = Nanos::new(5_000_000);

/// What the script says after the link.
const DONE: &str = "is where it dips";

/// How many clicks the terminal's program heard: the ends of their reports, which the terminal echoes.
fn released(h: &App) -> usize {
    screens(h)
        .split("[<0;")
        .skip(1)
        .filter(|report| report.split_once('m').is_some_and(|(at, _)| !at.contains('M')))
        .count()
}

/// Clicks `offset` from the top left of the terminal.
fn click_in_terminal(h: &mut App, offset: egui::Vec2) {
    let at = h.get_by_label("Terminal").rect().min + offset;
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn a_plain_click_on_an_agents_link_moves_the_playhead_and_shows_the_timeline() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    hum(&session, &folder.path().join("hum.wav"), SessionTime::new(Nanos::new(0)));
    let cx = CallContext::local();
    let moment = SessionTime::new(MOMENT);
    let name = MaxLen::new("the dip".to_owned()).expect("short");
    let link = block_on(session.served().view().link(&cx, TargetOwned::Time(moment), name)).expect("there is room");
    assert_eq!(link.as_str(), "sw:1/the-dip");

    let mut h = app_on(session.clone());
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(AgentWidget::default()));
    h.run_steps(4);
    // it takes the mouse and links in the first cells; a click it hears would show in its input
    let file = folder.path().join("links.sh");
    let script = format!("printf '\\033[?1000h\\033[?1006h%s %s' '{}' '{DONE}'\ncat\n", link.as_str());
    std::fs::write(&file, script).expect("the scratch folder takes it");
    run_script(&mut h, &file);
    until(&mut h, "the link on the screen", |h| screens(h).contains(DONE));
    assert!(h.query_by_label(SOUND_LANE).is_none(), "the agent's tile hides the timeline");
    let playhead = || {
        let view = block_on(session.served().view().get(&CallContext::local())).expect("readable");
        view.cursors.playhead
    };
    assert_ne!(playhead(), Some(moment));

    click_in_terminal(&mut h, vec2(200.0, 60.0));
    until(&mut h, "a click beside the link in the program's input", |h| released(h) == 1);
    click_in_terminal(&mut h, vec2(20.0, 8.0));
    until(&mut h, "the timeline in front", |h| h.query_by_label(SOUND_LANE).is_some());
    assert_eq!(playhead(), Some(moment));
    h.run_steps(30);
    assert_eq!(playhead(), Some(moment), "the timeline stands there and tells no other place");

    let agent = |widget: &dyn ve_widget::Widget| sw_agent_ui::tile_of(widget).is_some();
    h.state_mut().app_mut().shell_mut().reveal_widget(agent).expect("the agent's tile stays open");
    until(&mut h, "the agent's tile again", |h| screens(h).contains(DONE));
    // a click beside it is heard after all that came before
    click_in_terminal(&mut h, vec2(200.0, 60.0));
    until(&mut h, "the next click in its input", |h| released(h) >= 2);
    assert_eq!(released(&h), 2, "the program heard nothing of the click on the link");
}
