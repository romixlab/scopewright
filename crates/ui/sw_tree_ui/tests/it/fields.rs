//! The label of a stream is dragged as the track it is recorded on (TL-383), and as the item itself (DEV-43).

use crate::{Bench, ROLE, View, scroll_to};
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_fields_ui::{DeviceItem, DraggedField, dragged, dragged_item};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The stream, and its label in the tree: its kind and its name.
const PATH: &str = "plug.current";
const LABEL: &str = "streamcurrent";

/// Drags the label of the stream a little and tells the field and the item that are dragged then; lets go again.
fn drag(h: &mut Harness<'_, View>) -> (Option<Arc<DraggedField>>, Option<DeviceItem>) {
    scroll_to(h, LABEL);
    let from = h.get_by_label(LABEL).rect().center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.hover_at(from);
    h.step();
    h.event(button(from, true));
    h.step();
    let to = from + vec2(60.0, 20.0);
    h.hover_at(to);
    h.run_steps(2);
    let carried = (dragged(&h.ctx), dragged_item(&h.ctx));
    h.event(button(to, false));
    h.run_steps(2);
    carried
}

#[test]
fn the_label_of_a_stream_is_dragged_once_it_is_recorded() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    let item = DeviceItem { role: ROLE.to_owned(), path: PATH.to_owned() };
    assert_eq!(drag(&mut h), (None, Some(item.clone())), "nothing is recorded yet: a panel alone takes it");

    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")),
        path: MaxLen::new(PATH.to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(bench.api.capture().record(&CallContext::local(), spec)).expect("a run");
    let (track, _) = bench.commands.recorded_from(ROLE, PATH).expect("it has a track");
    bench.device.plug().measure(ww_si::Fixed::new(250));
    let since = std::time::Instant::now();
    while bench.commands.track_fields(track) == sw_commands::TrackFields::None
        || bench.commands.track_fields(track) == sw_commands::TrackFields::Items(Vec::new())
    {
        assert!(since.elapsed() < std::time::Duration::from_secs(10), "the sample never came");
        std::thread::yield_now();
    }
    let (field, carried) = drag(&mut h);
    let field = field.expect("recorded: it is dragged");
    assert_eq!(carried, Some(item), "a panel takes it as before");
    assert!(field.name.contains("current"), "{field:?}");
    assert_eq!(field.off_axis(), None, "a number goes on an axis");
}
