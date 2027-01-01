//! The ways to a terminal in the app (UART-5): the command palette, a device's card and the Agent panel. A port has one tile,
//! which each of them brings to the front.

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_api::sw_api_types::RoleOwned;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on, rail_button};

type App = Harness<'static, Settled>;

/// The role the hub gives the dongle.
const ROLE: &str = "portwright0";

/// The app with a fake dongle, connected; its library is in `root`.
fn bench(root: &tempfile::TempDir) -> (App, Arc<FakePortwright>) {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_folders(sw_paths::Folders::under(root.path().to_owned()));
    let (hub, device) = (FakeHub::new(), Arc::new(FakePortwright::new()));
    hub.plug("portwright", "0A1B", device.clone());
    session.commands().use_hub(Arc::new(hub));
    let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role"));
    let api = session.commands().caller();
    block_on(api.hub().connect(&CallContext::local(), role)).expect("the dongle is found");
    (app_on(session), device)
}

/// The ports the terminals of the app are on.
fn terminals(h: &App) -> Vec<(String, String)> {
    h.state().app().shell().widgets().filter_map(sw_terminal_ask::on_port).collect()
}

fn on(port: &str) -> (String, String) {
    (ROLE.to_owned(), port.to_owned())
}

/// Clicks the first button `label`.
fn press(h: &mut App, label: &str) {
    let mut named = h.query_all_by_label(label);
    let button = named.find(|node| node.accesskit_node().role() == Role::Button && !node.accesskit_node().is_disabled());
    button.unwrap_or_else(|| panic!("no button {label}")).click();
    drop(named);
    h.run_steps(4);
}

/// Picks the first entry of the command palette that `query` finds, once it names `entry`.
fn pick(h: &mut App, query: &str, entry: &str) {
    // a terminal keeps Ctrl K for its program
    h.ctx.memory_mut(|memory| memory.focused().inspect(|&id| memory.surrender_focus(id)));
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text(query.to_owned()));
    until(h, "the entry is listed", |h| h.query_all_by_label_contains(entry).next().is_some());
    h.key_press(Key::Enter);
    h.run_steps(6);
}

#[test]
fn a_port_opens_from_the_palette_and_typing_goes_to_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (mut h, device) = bench(&root);
    pick(&mut h, "$ uart[0]", "Terminal: portwright uart[0]");
    until(&mut h, "its tile is there", |h| terminals(h) == [on("uart[0]")]);
    let uart = &device.uarts()[0];
    until(&mut h, "the port is heard", |_| uart.is_rx_open());
    h.run_steps(6);
    h.event(egui::Event::Text("a".to_owned()));
    until(&mut h, "the key arrives", |_| uart.sent() == b"a");
}

#[test]
fn a_port_with_a_terminal_open_brings_that_tile_to_the_front() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _device) = bench(&root);
    pick(&mut h, "$ uart[0]", "Terminal: portwright uart[0]");
    until(&mut h, "its tile is there", |h| terminals(h) == [on("uart[0]")]);

    rail_button(&h, Page::Devices.title()).click();
    h.run_steps(4);
    assert_eq!(h.state().app().page(), Page::Devices);
    pick(&mut h, "$ uart[0]", "Terminal: portwright uart[0]");
    until(&mut h, "its page is in front", |h| h.state().app().page() == Page::Timeline);
    assert_eq!(terminals(&h), [on("uart[0]")], "no second one");
}

#[test]
fn the_card_of_a_device_with_several_ports_lists_them() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _device) = bench(&root);
    rail_button(&h, Page::Devices.title()).click();
    until(&mut h, "the card is there", |h| h.query_by_label("Open terminal").is_some());
    press(&mut h, "Open terminal");
    until(&mut h, "its ports are listed", |h| h.query_by_label("portwright uart[1]").is_some());
    assert_eq!(terminals(&h), [on("")]);
    press(&mut h, "portwright uart[1]");
    until(&mut h, "the tile is on the port", |h| terminals(h) == [on("uart[1]")]);
}

#[test]
fn the_agent_panel_opens_the_list_of_terminals() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _device) = bench(&root);
    rail_button(&h, "Agent").click();
    h.run_steps(4);
    press(&mut h, "Terminal");
    until(&mut h, "a shell and the ports are listed", |h| {
        h.query_by_label("Shell on this PC").is_some() && h.query_by_label("portwright uart[0]").is_some()
    });
    assert_eq!(terminals(&h), [(String::new(), String::new())]);
}
