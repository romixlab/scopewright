//! The Share panel, headless through `egui_kittest`, over the real command API behind its gate, with links that are made up.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod made_up;

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use made_up::{LINK, MadeUp, guest, join, share};
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_commands::Commands;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ShareSettings;
use sw_share_api::{GuestPresence, JoinStateOwned, SharePhase};
use sw_share_ui::{CONNECT, NAME_FIELD, SharePanel};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};

type Panel = Harness<'static, SharePanel>;

/// The panel over `links`, or over none where the app shares nothing.
fn panel(links: Option<&Arc<MadeUp>>) -> Panel {
    panel_of(links, 520.0)
}

/// [panel], `width` wide.
fn panel_of(links: Option<&Arc<MadeUp>>, width: f32) -> Panel {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    if let Some(links) = links {
        commands.use_sharer(Arc::clone(links) as Arc<dyn sw_commands::Sharer>);
    }
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let api = sw_api::Caller::local(Arc::new(commands.clone().served())).promises(runtime);
    let ui = |panel: &mut SharePanel, ui: &mut egui::Ui| {
        panel.poll(ui.ctx());
        panel.ui(ui, Some(&ShareSettings::default()));
        panel.dialog_ui(ui.ctx());
    };
    let mut h = sw_ui_testkit::settled(vec2(width, 900.0), manual, ui, SharePanel::new(&commands, api));
    h.run_steps(4);
    h
}

fn click(h: &mut Panel, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

fn shows(h: &Panel, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn it_says_what_a_guest_sees_and_why_an_unsaved_project_is_not_shared() {
    let h = panel(Some(&Arc::default()));
    for text in [
        "the whole project file, with everything in it",
        "what you removed as long as the file still holds it",
        "a guest can keep",
        "sees the IP addresses of both PCs",
    ] {
        assert!(shows(&h, text), "{text}");
    }
    assert!(h.get_by_role_and_label(Role::Button, "Make a link").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::Button, "End all links").accesskit_node().is_disabled());
}

#[test]
fn at_the_usual_width_of_the_left_panel_no_control_is_cut() {
    let width = ve_theme::Tokens::default().chrome.side_panel_default;
    let links = Arc::new(MadeUp::default());
    links.set(vec![share(1, SharePhase::Live, vec![])], vec![]);
    let h = panel_of(Some(&links), width);
    let controls = [
        "Goes on after a close or a restart",
        "Ask me about each newcomer",
        "Guests see each other",
        "Until I end it",
        "Make a link",
        "End all links",
    ];
    for control in controls {
        let rect = h.get_by_label(control).rect();
        assert!(rect.left() >= 0.0 && rect.right() <= width, "{control} at {rect} in a panel {width} wide");
    }
}

#[test]
fn the_person_answers_who_asks_and_ends_who_looks() {
    let links = Arc::new(MadeUp::default());
    let guests = vec![
        guest(1, "Ada", GuestPresence::Asks),
        guest(2, "Bob", GuestPresence::Asks),
        guest(3, "Eve", GuestPresence::Looks),
    ];
    links.set(vec![share(1, SharePhase::Live, guests), share(2, SharePhase::Expired, vec![])], vec![]);
    let mut h = panel(Some(&links));
    assert!(shows(&h, "calls themselves “Ada”"), "a name is a claim");
    assert_eq!(
        h.state().summary().map(|summary| (summary.text, summary.is_asked)),
        Some(("2 guests ask to look".to_owned(), true))
    );
    assert!(shows(&h, "1 link that ended"), "under a fold");
    for button in ["Let Ada in", "Refuse Bob", "End Eve", "End all links"] {
        click(&mut h, button);
    }
    assert_eq!(links.take(), ["answer 1 1 true", "answer 1 2 false", "end_guest 1 3", "end_all"]);
}

#[test]
fn a_switch_of_the_link_keeps_its_guests_apart() {
    let links = Arc::new(MadeUp::default());
    links.set(vec![share(1, SharePhase::Live, vec![])], vec![]);
    let mut h = panel(Some(&links));
    h.get_by_label("Guests see each other").click();
    h.run_steps(4);
    assert_eq!(links.take(), ["set_together 1 false"]);
}

#[test]
fn copy_link_puts_it_on_the_clipboard_and_never_on_the_screen() {
    let links = Arc::new(MadeUp::default());
    links.set(vec![share(1, SharePhase::Live, vec![])], vec![]);
    let mut h = panel(Some(&links));
    h.get_by_role_and_label(Role::Button, "Copy link").click();
    let mut copied = Vec::new();
    for _ in 0..4 {
        h.step();
        copied.extend(h.output().platform_output.commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
    }
    assert_eq!(copied, [LINK]);
    assert!(!shows(&h, LINK));
}

#[test]
fn a_link_of_another_pc_is_dialled_only_after_a_name_and_a_click() {
    let links = Arc::new(MadeUp::default());
    let mut h = panel(Some(&links));
    h.state_mut().ask_to_join(LINK);
    h.run_steps(4);
    assert!(h.get_by_role_and_label(Role::Button, CONNECT).accesskit_node().is_disabled(), "no name yet");
    h.get_by_role_and_label(Role::TextInput, NAME_FIELD).type_text("Ada");
    h.run_steps(2);
    assert!(links.take().is_empty(), "nothing is sent before the click");
    click(&mut h, CONNECT);
    assert_eq!(links.take(), ["join Ada"]);

    // the project shows itself once its owner says yes
    links.set(vec![], vec![join(1, JoinStateOwned::Ready)]);
    h.run_steps(4);
    assert_eq!(links.take(), ["show 1"]);
}

#[test]
fn a_refusal_says_what_to_do_and_a_dead_link_can_only_be_left() {
    let links = Arc::new(MadeUp::default());
    links.set(vec![], vec![join(1, JoinStateOwned::Refused)]);
    let mut h = panel(Some(&links));
    assert!(shows(&h, "The other PC refused"));
    assert!(shows(&h, "Ask the owner for a new link"));
    assert!(h.get_by_role_and_label(Role::Button, "Show").accesskit_node().is_disabled());
    click(&mut h, "Leave");
    assert_eq!(links.take(), ["leave 1"]);
}

#[test]
fn without_links_of_the_app_it_says_why() {
    let mut h = panel(None);
    h.run_steps(4);
    assert!(shows(&h, "this session shares nothing"));
}

#[test]
fn it_looks_as_it_did() {
    let links = Arc::new(MadeUp::default());
    let guests = vec![guest(1, "Ada", GuestPresence::Asks), guest(2, "Bob", GuestPresence::Looks)];
    links.set(vec![share(1, SharePhase::Live, guests)], vec![join(1, JoinStateOwned::WaitsForYes)]);
    let mut h = panel(Some(&links));
    h.run_steps(4);
    h.snapshot_options("share_panel", &sw_ui_testkit::snapshot_options());
}
