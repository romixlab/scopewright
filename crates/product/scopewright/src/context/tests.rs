//! What an area over a tile is told, from the frame of a bare window.

use super::*;
use egui::{RawInput, pos2, vec2};
use serde_json::json;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_items::area_note::AreaSourceOwned;
use ve_app::prelude::Widget;
use ww_si::Nanos;

/// What a program could have written over its tile.
const SECRET: &str = "password hunter2";

/// Against a hang only: the frame after the question answers it.
const FRAMES_MAX: usize = 4;

/// Where the tile of a test is.
fn room() -> Rect {
    Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 100.0))
}

/// A frame of the window `ctx` drawn by `draw`.
fn frame(ctx: &Context, draw: impl FnMut(&mut Ui)) {
    let mut drawn = ctx.run_ui(RawInput::default(), draw);
    drawn.textures_delta.clear();
}

/// What an area over [room] is told of what `draw` draws.
fn asked(mut draw: impl FnMut(&mut Ui)) -> Under {
    let ctx = Context::default();
    frame(&ctx, &mut draw);
    let question = ve_picture::ask_about(&ctx, ctx.viewport_id(), Region::rect(room())).expect("none is asked yet");
    let mut answers = (0..FRAMES_MAX).filter_map(|_| {
        frame(&ctx, &mut draw);
        told(&ctx, question, &[])
    });
    answers.next().expect("the window drew")
}

/// Tells of a tile in [room] saved as `kind` and headed [SECRET], whose kind is titled `base_title`.
fn tile(ui: &Ui, (kind, base_title): (&str, &str), saved: &Value) {
    let place = Place::of(ui, room(), ui.unique_id());
    let of = Of { place: &place, kind, title: SECRET, base_title };
    tell(ui.ctx(), &of, || Some(saved.clone()));
}

/// The one widget `under` has.
fn one(under: &Under) -> &WidgetContextOwned {
    let [one] = under.widgets.as_slice() else {
        panic!("one tile: {under:?}")
    };
    one
}

fn bound() -> Value {
    json!({ "record": vec![7; 16], "nonce": 3, "track": 9 })
}

fn track() -> TrackRef {
    TrackRef { run: RunId { record: [7; 16], nonce: 3 }, track: TrackId(9) }
}

fn device(role: &str, path: &str) -> WidgetSourceOwned {
    WidgetSourceOwned::Device(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
        path: MaxLen::new(path.to_owned()).expect("short"),
    })
}

/// Every kind of tile a layout or a menu opens is in the tables: one that is not would be blank in each report.
#[test]
fn every_tile_the_app_opens_is_known() {
    let menus = [
        sw_agent_ui::AGENT_INFO,
        sw_actors_ui::AGENTS_INFO,
        sw_data_ui::DATA_INFO,
        sw_decode_ui::DECODERS_INFO,
        sw_devices_ui::DEVICES_INFO,
        sw_portwright_ui::farm::FARM_INFO,
    ];
    let of_menus = menus.into_iter().map(|info| (info.spawn_fn)());
    let of_layouts = sw_panels::widget_kinds().map(|kind| (kind.spawn)(None));
    let own: [Box<dyn Widget>; 2] = [
        Box::new(sw_timeline_ui::TimelinePanel::default()),
        Box::new(sw_timeline_ui::DemoXyWidget::default()),
    ];
    for widget in of_menus.chain(of_layouts).chain(own) {
        let (kind, title) = (widget.typetag_name(), widget.base_title());
        assert!(known(kind, title).is_some(), "{kind}, titled {title}, is in no table");
    }
}

#[test]
fn a_tile_of_recorded_data_tells_its_title_its_kind_and_its_track() {
    let under = asked(|ui| tile(ui, ("HistogramWidget", "Histogram"), &json!({ "bound": bound() })));
    let told = one(&under);
    assert_eq!((told.kind.as_str(), told.title.as_str()), ("histogram", SECRET));
    assert_eq!(told.source, Some(WidgetSourceOwned::Track(track())));
    assert_eq!(told.holds, Holds::Recorded);
    assert_eq!((under.left_out, under.time), (Count::new(0), None));
}

#[test]
fn a_terminal_is_marked_as_one_and_tells_none_of_its_text() {
    let port = json!({ "role": "pw0", "port": "uart[0]" });
    for (kind, base_title, saved, source) in [
        ("AgentWidget", "Agent", json!({ "tile": 4 }), None),
        ("UartWidget", "UART", port, Some(device("pw0", "uart[0]"))),
        ("RoleWidget", "Log", json!({ "place": { "role": "pw0", "path": "" } }), Some(device("pw0", ""))),
    ] {
        let under = asked(|ui| tile(ui, (kind, base_title), &saved));
        let told = one(&under);
        assert_eq!((told.holds, &told.source), (Holds::Terminal, &source), "{kind}");
        assert!(told.line.is_empty() && told.fields.is_empty() && told.cells.is_none(), "{told:?}");
    }
}

#[test]
fn a_tile_the_app_does_not_know_counts_as_a_terminal_and_keeps_its_heading_to_itself() {
    for kind in ["RadarWidget", DEVICE_PANEL] {
        let under = asked(|ui| tile(ui, (kind, "Radar"), &json!({})));
        let told = one(&under);
        assert_eq!((told.kind.as_str(), told.title.as_str()), ("Radar", "Radar"), "not {SECRET}");
        assert_eq!((told.holds, &told.source), (Holds::Terminal, &None));
    }
}

#[test]
fn a_table_and_its_tile_are_told_as_one() {
    let at = SessionTime::new(Nanos::new(1_200));
    let time = Some(ProposedTime { at, from: TimeFrom::Told });
    let under = asked(|ui| {
        ve_picture::tell(ui, room().shrink(5.0), ve_picture::Holds::Recorded, |_| {
            let mut rows = ve_picture::Cells::new(["start", "peak"]);
            rows.push(["1.2 µs", "0.5"]);
            rows.leave_out(2);
            let shows = Shows { source: None, time };
            Some(
                Told::new("event table", "Table of bursts")
                    .with_line("3 rows, 2 columns")
                    .with_cells(rows)
                    .with_value(shows),
            )
        });
        tile(ui, ("EventTableWidget", "Event table"), &json!({ "bound": bound() }));
    });
    let told = one(&under);
    assert_eq!((told.line.as_str(), &told.source), ("3 rows, 2 columns", &Some(WidgetSourceOwned::Track(track()))));
    let cells = told.cells.as_ref().expect("the rows");
    assert_eq!(cells.columns.iter().map(|name| name.as_str()).collect::<Vec<_>>(), ["start", "peak"]);
    let row: Vec<_> = cells.rows.iter().flat_map(|row| row.cells.iter().map(|cell| cell.as_str())).collect();
    assert_eq!((row, cells.rows_left_out), (vec!["1.2 µs", "0.5"], Count::new(2)));
    assert_eq!(under.time, time, "the rows' time is proposed");
}

#[test]
fn the_time_of_a_timeline_goes_before_that_of_a_table() {
    let shows = |ns, from| Shows {
        source: None,
        time: Some(ProposedTime { at: SessionTime::new(Nanos::new(ns)), from }),
    };
    let under = asked(|ui| {
        for (kind, ns, from) in [("timeline", 5, TimeFrom::Drawing), ("event table", 1, TimeFrom::Told)] {
            ve_picture::tell(ui, room(), ve_picture::Holds::Recorded, |_| Some(Told::new(kind, kind).with_value(shows(ns, from))));
        }
    });
    assert_eq!(under.time, shows(5, TimeFrom::Drawing).time);
    let kinds: Vec<_> = under.widgets.iter().map(|widget| widget.kind.as_str()).collect();
    assert_eq!(kinds, ["event table", "timeline"], "the one drawn last is in front");
}

#[test]
fn a_tile_beside_the_area_tells_nothing() {
    let under = asked(|ui| {
        let away = room().translate(vec2(0.0, 300.0));
        let place = Place::of(ui, away, ui.unique_id());
        let of = Of {
            place: &place,
            kind: "HistogramWidget",
            title: "Histogram",
            base_title: "Histogram",
        };
        tell(ui.ctx(), &of, || panic!("what is saved of it is not asked for"));
    });
    assert!(under.widgets.is_empty(), "{under:?}");
}

#[test]
fn a_source_is_read_from_what_a_layout_keeps() {
    let side = |channel: u16| json!({ "record": vec![7; 16], "nonce": 3, "track": 9, "channel": channel });
    let channel = |channel| SeriesChannel { run: track().run, track: track().track, channel };
    let pair = TrackPair { x: channel(0), y: channel(1) };
    let bus = json!({ "role": "pw0", "bus": "i2c[0]" });
    let cases = [
        (json!({ "bound": bound() }), Some(WidgetSourceOwned::Track(track()))),
        (json!({ "bound": { "x": side(0), "y": side(1) } }), Some(WidgetSourceOwned::Pair(pair))),
        (bus, Some(device("pw0", "i2c[0]"))),
        (json!({ "bound": null }), None),
        (json!({ "bound": { "record": [7, 300], "nonce": 3, "track": 9 } }), None),
        (json!({ "role": "" }), None),
        (json!({ "role": "no role at all" }), None),
        (json!({}), None),
    ];
    for (saved, source) in cases {
        assert_eq!(source_of(&saved), source, "{saved}");
    }
}

fn note(kind: &str, title: &str, source: Option<AreaSourceOwned>) -> AreaNoteOwned {
    AreaNoteOwned {
        kind: cut_text(kind),
        title: cut_text(title),
        source,
        context: cut_text(""),
    }
}

#[test]
fn a_noted_tile_is_told_by_its_kind_and_source() {
    let bus = |path: &str| AreaSourceOwned::Device { role: cut_text("pw0"), path: cut_text(path) };
    let tile = ("I2cWidget", "I2C1", "I2C");
    let saved = || Some(json!({ "role": "pw0", "bus": "i2c[0]" }));
    let is_it = |note: &AreaNoteOwned| is_noted(note, tile, saved);
    assert!(is_it(&note("I2C commander", "whatever it was headed", Some(bus("i2c[0]")))));
    assert!(!is_it(&note("I2C commander", "I2C1", Some(bus("i2c[1]")))), "another bus");
    assert!(!is_it(&note("UART terminal", "I2C1", Some(bus("i2c[0]")))), "another kind");
    assert!(is_it(&note("I2C commander", "I2C1", None)), "by its title without a source");
    assert!(!is_it(&note("I2C commander", "I2C2", None)));
}

/// A comment keeps no title of a terminal, for a program writes it (TL-364).
#[test]
fn a_noted_terminal_is_told_by_its_kind() {
    let unbound = || Some(json!({}));
    for (called, kind) in [
        ("agent", "AgentWidget"),
        ("script", "ScriptWidget"),
        ("agents", "AgentsWidget"),
        ("farm", "FarmWidget"),
    ] {
        let is_it = |called: &str| is_noted(&note(called, "", None), (kind, SECRET, "Its kind"), unbound);
        assert!(is_it(called), "an open {called} tile, whatever it is headed");
        assert!(!is_it("UART terminal"), "another kind");
    }
    let uart = ("UartWidget", SECRET, "UART terminal");
    let on_port = || Some(json!({ "role": "pw0", "port": "uart[0]" }));
    assert!(is_noted(&note("UART terminal", "", None), uart, unbound));
    assert!(!is_noted(&note("UART terminal", "", None), uart, on_port), "the note would name its port");
}

/// A comment keeps no channel of a pair, so either shows it.
#[test]
fn a_noted_pair_is_told_by_its_tracks() {
    let side = |track: u64, channel: u16| json!({ "record": vec![7; 16], "nonce": 3, "track": track, "channel": channel });
    let pair = AreaSourceOwned::Pair { run: track().run, x: TrackId(9), y: TrackId(4) };
    let of = |y: u64| {
        is_noted(&note("XY view", "", Some(pair.clone())), ("XyWidget", "XY", "XY"), || {
            Some(json!({ "bound": { "x": side(9, 1), "y": side(y, 2) } }))
        })
    };
    assert!(of(4));
    assert!(!of(5));
}

#[test]
fn a_tile_opens_again_by_the_kind_a_layout_knows() {
    let kind = kind_of("event table").expect("a layout opens one");
    assert!(sw_panels::widget_kind(kind).is_some());
    assert_eq!(kind_of("no such tile"), None);
}
