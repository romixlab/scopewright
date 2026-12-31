//! The button that makes a lane of the filter in force (NET-7), and a panel that opens on a filter (NET-6).

use crate::panel::{panel, write};
use crate::{capture, opened};
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, PacketsInfoOwned};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_session_api::Session as _;
use sw_net::Asked;
use sw_net_ui::PACKETS_VIEW;
use sw_panel_testkit::{Bench, Opened, shows, until, until_some};
use wire_weaver::CallContext;

const BUTTON: &str = "Make a lane";

fn is_off(h: &Harness<'_, Opened>) -> bool {
    h.get_by_label(BUTTON).accesskit_node().is_disabled()
}

/// The packet lanes of the session of `bench`.
fn lanes(bench: &Bench) -> Vec<PacketsInfoOwned> {
    let served = bench.commands.clone().served();
    let list = futures_lite::future::block_on(served.session().analyses().list(&CallContext::local())).expect("listed");
    AnalysesByKind::of(list.into_inner()).packets
}

#[test]
fn the_button_makes_a_lane_of_the_filter_in_force_and_says_why_it_cannot() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80, 53].into_iter());
    assert!(is_off(&h), "no filter");
    h.get_by_label(BUTTON).hover();
    until(&mut h, "the reason", |h| shows(h, "The filter is empty"));

    write(&mut h, "udp.prt == 53");
    until(&mut h, "what is wrong", |h| shows(h, "no field is called udp.prt"));
    assert!(is_off(&h), "a wrong filter");
    for _ in 0.."prt == 53".len() {
        h.key_press(Key::Backspace);
    }
    h.get_by_label("Packet filter").type_text("port == 53");
    h.key_press(Key::Enter);
    until(&mut h, "the ones that pass", |h| shows(h, "2 of 3 packets pass.") && !is_off(h));

    h.get_by_label(BUTTON).click();
    let lane = until_some(&mut h, "the lane", |_| lanes(&bench).pop().filter(|lane| lane.packets.get() == 2));
    assert_eq!((lane.settings.filter.as_str(), lane.settings.label), ("udp.port == 53", None));
    until(&mut h, "the button again", |h| !is_off(h));
    assert_eq!(lanes(&bench).len(), 1, "one click, one lane");
}

#[test]
fn a_panel_opens_on_the_filter_it_was_asked_for_and_takes_the_keys_to_ask() {
    let bench = Bench::start();
    // no worker lies beside a test
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    let track = opened(&bench, &capture([53, 80].into_iter()));
    let kind = sw_panels::widget_kind(PACKETS_VIEW).expect("the kind is linked");
    let show = |asked| {
        bench.commands.packet_panels().leave(track, asked);
        bench.show((kind.spawn)(Some(&WidgetSourceOwned::Track(track))), vec2(1_200.0, 800.0))
    };
    let mut h = show(Asked { filter: "udp.port == 80".to_owned(), asks: false });
    until(&mut h, "the one that passes", |h| shows(h, "1 of 2 packets pass."));
    assert!(!h.get_by_label("Packet filter").is_focused());

    let mut h = show(Asked { filter: String::new(), asks: true });
    until(&mut h, "the packets", |h| shows(h, "2 of 2 packets pass."));
    assert!(h.get_by_label("Packet filter").is_focused(), "it asks for a filter");
}
