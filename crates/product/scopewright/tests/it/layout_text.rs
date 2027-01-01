//! The layout as text in its tile (PLAT-9): an edit that is applied moves the tiles of the real app, Undo and the way back
//! are a click each, and a text with an error changes nothing.

use egui::{Key, Modifiers, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, TileNumber, WidgetSourceOwned};
use sw_api::sw_layouts_api::{LayoutText as _, Layouts as _, WidgetPlace};
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Percent;

use crate::keep::{until, while_drawn};
use crate::settled::TestSession;
use crate::tiles::{agent, join};
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// The text, by its label.
const TEXT: &str = "Layout text";
const APPLY: &str = "Apply";
const UNDO: &str = "Undo";
const BACK: &str = "Back to the layout as it came";

/// An agent opens a view of `kind` at a side of a tile, over half its room: it learns the number of the tile.
fn open(h: &mut App, session: &TestSession, (kind, role): (&str, Option<&str>), at: Option<(WidgetPlace, TileNumber)>) -> TileNumber {
    let source = role.map(|role| {
        WidgetSourceOwned::Device(SourceRefOwned {
            role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
            path: MaxLen::new(String::new()).expect("empty"),
        })
    });
    let kind = MaxLen::new(kind.to_owned()).expect("short");
    let (place, tile) = at.unzip();
    let share = at.map(|_| Percent::new(50));
    let opened = while_drawn(h, session.served().layouts().open_widget(&agent(), kind, source, place, tile, share));
    opened.expect("a known kind").tile.expect("the app drew it")
}

/// Where the views of pw0 and of pw1 say that none is connected, once both are drawn.
fn rects(h: &App) -> Option<[Rect; 2]> {
    let rect = |role| Some(h.query_by_label(&format!("No device connected as {role}, waiting"))?.rect());
    Some([rect("pw0")?, rect("pw1")?])
}

fn is_over(h: &App) -> bool {
    rects(h).is_some_and(|[first, second]| first.bottom() < second.top())
}

fn is_beside(h: &App) -> bool {
    rects(h).is_some_and(|[first, second]| first.right() < second.left())
}

fn is_off(h: &App, button: &str) -> bool {
    h.get_by_label(button).accesskit_node().is_disabled()
}

/// Writes `text` in place of all that the tile holds.
fn write(h: &mut App, text: &str) {
    h.get_by_label(TEXT).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_label(TEXT).type_text(text);
    h.run_steps(2);
}

/// Where each open tile is held in memory: one that is built again is held elsewhere.
fn held(h: &App) -> Vec<usize> {
    let mut held: Vec<usize> = h.state().app().shell().open_widgets().map(|open| sw_panels::tile::held(open.widget)).collect();
    held.sort_unstable();
    held
}

/// The app with the view of pw0 over that of pw1, and the layout as text beside both; the text too.
fn app() -> (App, String) {
    let session = TestSession::new("roman", [1; 16]);
    join(&session);
    let mut h = app_on(session.clone());
    let first = open(&mut h, &session, (sw_panels::DEVICE_API, Some("pw0")), None);
    let text = open(&mut h, &session, (sw_script_ui::LAYOUT_TEXT, None), Some((WidgetPlace::Beside, first)));
    assert_ne!(text, first);
    open(&mut h, &session, (sw_panels::DEVICE_API, Some("pw1")), Some((WidgetPlace::Below, first)));
    until(&mut h, "the tiles and the text", |h| h.query_by_label(TEXT).is_some() && is_over(h));
    h.get_by_label("Read again").click();
    h.run_steps(4);
    let cx = CallContext::local();
    let read = while_drawn(&mut h, session.served().layouts().text().get(&cx))
        .expect("a window shows one")
        .into_inner();
    (h, read)
}

/// `text` with the view of pw1 beside that of pw0.
fn beside(text: &str) -> String {
    assert_eq!(text.matches("column ").count(), 1, "one split has its tiles one over the other: {text}");
    text.replace("column ", "row ")
}

#[test]
fn every_widget_of_the_app_goes_to_text_and_back() {
    let place = json!({ "viewport": 0, "floating": false, "alone": false });
    let all = ve_app::registered_widgets();
    assert!(all.len() > 10, "the app links its widgets in");
    for (group, infos) in all.chunks(sw_layouts::text::TILES_MAX).enumerate() {
        let widget = |info: &&ve_widget::WidgetInfo| serde_json::to_value((info.spawn_fn)()).expect("each is saved");
        let slots: Vec<Value> = infos
            .iter()
            .zip(0_u64..)
            .map(|(info, id)| json!({ "id": id, "widget": widget(info), "frame": { "placement": place } }))
            .collect();
        let mut tiles = serde_json::Map::new();
        tiles.insert(
            "999".to_owned(),
            json!({ "Container": { "Tabs": { "children": (0..slots.len()).collect::<Vec<_>>(), "active": 0 } } }),
        );
        tiles.extend((0..slots.len()).map(|id| (id.to_string(), json!({ "Pane": id }))));
        let tree = json!({ "id": 1, "root": 999, "height": null, "width": null, "tiles": { "next_tile_id": 1000, "tiles": tiles, "invisible": [] } });
        let desk = json!({ "title": "Timeline", "widgets": { "slots": slots, "next_id": 999, "scope": "s" }, "tree": tree });
        let layout = sw_layouts::Layout {
            shell: json!({ "windows": [], "shell": { "version": [4, 7], "desks": { "": { "timeline": desk } } } }),
            ..sw_layouts::Layout::default()
        };
        let text = sw_layouts::text::write(&layout, &sw_layouts::text::NoTracks);
        let back =
            sw_layouts::text::read(&text, &sw_layouts::text::NoTracks).unwrap_or_else(|why| panic!("group {group}: {why} in {text}"));
        let of = |layout: &sw_layouts::Layout| {
            let slots = layout.shell["shell"]["desks"][""]["timeline"]["widgets"]["slots"]
                .as_array()
                .expect("tiles")
                .clone();
            slots
                .into_iter()
                .map(|slot| (slot["id"].as_u64(), slot["widget"].clone()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(of(&back), of(&layout));
    }
}

#[test]
fn an_edit_of_the_text_moves_the_tiles_and_a_click_takes_it_back() {
    let (mut h, text) = app();
    assert!(is_off(&h, APPLY) && is_off(&h, UNDO) && is_off(&h, BACK), "nothing was changed by a text");
    let before = held(&h);

    write(&mut h, &beside(&text));
    until(&mut h, "the check of the text", |h| !is_off(h, APPLY));
    assert!(is_over(&h), "nothing moves before it is applied");
    h.get_by_label(APPLY).click();
    until(&mut h, "one beside the other", is_beside);
    assert_eq!(held(&h), before, "each tile is the one it was, the timeline with its playhead too");

    until(&mut h, "the way back", |h| !is_off(h, UNDO));
    h.get_by_label(UNDO).click();
    until(&mut h, "one over the other again", is_over);
    assert_eq!(held(&h), before);

    until(&mut h, "the text of now", |h| !is_off(h, "Read again"));
    write(&mut h, &beside(&text));
    until(&mut h, "the check of the text", |h| !is_off(h, APPLY));
    h.get_by_label(APPLY).click();
    until(&mut h, "one beside the other", is_beside);
    until(&mut h, "the way back", |h| !is_off(h, BACK));
    h.get_by_label(BACK).click();
    until(&mut h, "the layout as it came", is_over);
}

#[test]
fn an_error_is_told_at_its_line_and_the_tiles_stay() {
    let (mut h, text) = app();
    let before = held(&h);
    write(&mut h, &format!("no-such-word\n{}", beside(&text)));
    until(&mut h, "the error", |h| h.query_all_by_label_contains("Error: ").next().is_some());
    assert!(is_off(&h, APPLY), "a text with an error is not applied");
    assert!(is_over(&h));

    write(&mut h, &beside(&text));
    until(&mut h, "the text without it", |h| !is_off(h, APPLY));
    assert!(h.query_all_by_label_contains("Error: ").next().is_none());
    assert_eq!(held(&h), before);
}
