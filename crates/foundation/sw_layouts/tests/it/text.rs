//! A layout as text: what it says, that it comes back as it was, and what it refuses.

use serde_json::{Value, json};
use sw_layouts::text::{DEPTH_MAX, LineError, NoTracks, TEXT_MAX, TEXT_WINDOWS_MAX, TILES_MAX, TrackAt, Tracks, make_safe, read, write};
use sw_layouts::{Layout, NamedRole, Source, Widget};

/// The types of every tile the app has, and one it has not.
const KINDS: [&str; 35] = [
    "AgentsWidget",
    "AgentWidget",
    "AudioInWidget",
    "CameraWidget",
    "CanWidget",
    "ChartWidget",
    "EntryWidget",
    "DataWidget",
    "DecodersWidget",
    "RoleWidget",
    "DevicesWidget",
    "I2cWidget",
    "LogicWidget",
    "PacketsWidget",
    "FarmWidget",
    "RobotWidget",
    "OutputTile",
    "ScriptWidget",
    "LayoutTextWidget",
    "SpectrumWidget",
    "SpiWidget",
    "RecipeWidget",
    "SeriesWidget",
    "StepWidget",
    "DemoXyWidget",
    "HistogramWidget",
    "TimelinePanel",
    "XyWidget",
    "EventTableWidget",
    "StagePanel",
    "TrafficWidget",
    "DeviceApiWidget",
    "UartWidget",
    "TerminalWidget",
    "WidgetOfTomorrow",
];

const UART: TrackAt = TrackAt { record: [7; 16], nonce: u64::MAX, track: 3 };
const SCL: TrackAt = TrackAt { record: [8; 16], nonce: 9, track: 4 };
const OLD: TrackAt = TrackAt { record: [9; 16], nonce: 10, track: 5 };

/// A project with two tracks by the names given, and one more of the first name that is not found by it.
struct Project(&'static str, &'static str);

impl Tracks for Project {
    fn name_of(&self, track: TrackAt) -> Option<String> {
        let name = [(UART, self.0), (SCL, self.1), (OLD, self.0)].into_iter().find(|(at, _)| *at == track)?;
        Some(name.1.to_owned())
    }

    fn find(&self, name: &str) -> Option<TrackAt> {
        [(UART, self.0), (SCL, self.1)].into_iter().find(|(_, its)| *its == name).map(|(at, _)| at)
    }

    fn holds(&self, track: TrackAt) -> bool {
        [UART, SCL, OLD].contains(&track)
    }
}

const PROJECT: Project = Project("pw0/uart[0]", "pw0/gpio/scl");

fn bound(track: TrackAt) -> Value {
    json!({ "record": track.record, "nonce": track.nonce, "track": track.track })
}

/// What a tile of `kind` saves, with each form of value a widget has.
fn state(kind: &str) -> Value {
    let mut channel = bound(SCL);
    channel["channel"] = json!(1);
    json!({
        "type": kind,
        "bound": bound(UART),
        "x": channel,
        "before": bound(OLD),
        "zoom": 0.1_f32,
        "exact": 0.1_f64,
        "large": u64::MAX,
        "low": -3,
        "far": 1e300,
        "text": "two\nlines, \"quoted\" \\ \u{202e}",
        "on": true,
        "off": null,
        "colors": [1, 2, 3],
        "columns": [{ "name": "at", "width": 80.0 }, []],
        "one": ["only"],
        "none": [],
        "empty": {},
        "a name, with a comma": { "entry": 1, "-": 2, "": 3 },
    })
}

fn slot(id: usize, kind: &str, place: &Value) -> Value {
    json!({ "id": id, "widget": state(kind), "frame": { "size": "Wide", "collapsed": false, "grid_height": 0.25, "placement": place } })
}

/// A layout with a tile of every kind: in tabs, in splits, floating, popped out, and in no tree.
fn every_kind() -> Layout {
    let main = json!({ "viewport": 0, "floating": false, "alone": false });
    let places = [
        (30, json!({ "viewport": 0, "floating": true, "alone": false })),
        (31, json!({ "viewport": 2, "floating": false, "alone": false })),
        (32, json!({ "viewport": 3, "floating": false, "alone": true })),
    ];
    let place = |id: usize| places.iter().find(|(at, _)| *at == id).map_or(&main, |(_, place)| place);
    let slots: Vec<Value> = KINDS.iter().enumerate().map(|(id, kind)| slot(id, kind, place(id))).collect();
    let mut tiles = serde_json::Map::new();
    for id in 0..30 {
        tiles.insert((id + 10).to_string(), json!({ "Pane": id }));
    }
    let tabs: Vec<usize> = (10..38).collect();
    tiles.insert(
        "1".to_owned(),
        json!({ "Container": { "Linear": {
        "children": [2, 3], "dir": "Horizontal", "shares": { "shares": { "2": 2.5, "3": 0.001_234_567_8_f32 } },
    } } }),
    );
    tiles.insert("2".to_owned(), json!({ "Container": { "Tabs": { "children": tabs, "active": 12 } } }));
    tiles.insert(
        "3".to_owned(),
        json!({ "Container": { "Linear": {
        "children": [38, 39], "dir": "Vertical", "shares": { "shares": {} },
    } } }),
    );
    let tree = |id: u64, root: u64, tiles: &Value| json!({ "id": id, "root": root, "tiles": { "next_tile_id": 99, "tiles": tiles, "invisible": [] }, "height": null, "width": null });
    let source = Source::Track { record: UART.record, nonce: UART.nonce, track: UART.track };
    Layout {
        widgets: vec![Widget {
            kind: "event-table".to_owned(),
            source: Some(source),
            instance: 1,
        }],
        roles: vec![NamedRole {
            role: "pw0".to_owned(),
            product: "portwright".to_owned(),
            pin: None,
        }],
        shell: json!({
            "windows": [{ "project": "/p/a b.wwt", "rect": [1920.0, -20.5, 800.0, 600.0] }],
            "shell": {
                "version": [4, 7],
                "desks": { "": {
                    "timeline": {
                        "title": "Timeline",
                        "widgets": { "slots": slots, "next_id": 40, "scope": "s" },
                        "tree": tree(5, 1, &Value::Object(tiles)),
                        "extra": { "2": tree(6, 1, &json!({ "1": { "Pane": 31 } })) },
                        "shown": [3, 1],
                        "of_tomorrow": [true, false],
                    },
                } },
                "carried": { "kept": 1 },
            },
        }),
    }
}

/// The tiles of the page `timeline`, each by its number.
fn slots(layout: &Layout) -> Vec<Value> {
    let slots = &layout.shell["shell"]["desks"][""]["timeline"]["widgets"]["slots"];
    let mut slots = slots.as_array().expect("tiles").clone();
    slots.sort_by_key(|slot| slot["id"].as_u64());
    // what stands at its default is not in the text
    slots.iter_mut().for_each(|slot| {
        slot["frame"].as_object_mut().expect("a frame").remove("collapsed");
    });
    slots
}

fn refused(text: &str) -> (u32, String) {
    let error: LineError = read(text, &PROJECT).expect_err("a wrong text");
    (error.line.get(), error.to_string())
}

#[test]
fn every_kind_of_tile_comes_back_as_it_was() {
    let layout = every_kind();
    let text = write(&layout, &PROJECT);
    let back = read(&text, &PROJECT).unwrap_or_else(|error| panic!("{error} in\n{text}"));
    assert_eq!(write(&back, &PROJECT), text, "the text of what was read");
    assert_eq!(slots(&back), slots(&layout), "what each tile shows, its frame and its window");
    assert_eq!((&back.widgets, &back.roles), (&layout.widgets, &layout.roles));
    assert_eq!(back.shell["windows"], layout.shell["windows"]);
    let of = |layout: &Layout, field: &str| layout.shell["shell"]["desks"][""]["timeline"][field].clone();
    for field in ["title", "shown", "of_tomorrow"] {
        assert_eq!(of(&back, field), of(&layout, field), "{field}");
    }
    assert_eq!(back.shell["shell"]["carried"], layout.shell["shell"]["carried"]);
    assert_eq!(back.shell["shell"]["version"], layout.shell["shell"]["version"]);
}

#[test]
fn a_tile_the_shell_could_not_read_is_written_as_itself() {
    let mut layout = every_kind();
    let slot = &mut layout.shell["shell"]["desks"][""]["timeline"]["widgets"]["slots"][33];
    let own = slot["widget"].clone();
    slot["widget"] = json!({ "type": "ve_app::Unread", "saved": own, "why": "no such type", "title": "Tomorrow" });
    let back = read(&write(&layout, &PROJECT), &PROJECT).expect("its own text");
    assert_eq!(slots(&back)[33]["widget"], own, "kept whole, for the version that knows it");
}

#[test]
fn a_page_of_another_form_is_kept_whole() {
    let mut layout = every_kind();
    let page = &mut layout.shell["shell"]["desks"][""]["timeline"];
    page["tree"]["tiles"]["tiles"]["3"] = json!({ "Container": { "Grid": { "children": [38, 39], "layout": "Auto" } } });
    assert_eq!(read(&write(&layout, &PROJECT), &PROJECT).expect("its own text"), layout);

    layout.shell["shell"]["version"] = json!([3, 7]);
    assert_eq!(read(&write(&layout, &PROJECT), &PROJECT).expect("its own text"), layout, "an older shell");
    layout.shell = json!({ "tiles": "one" });
    assert_eq!(read(&write(&layout, &PROJECT), &PROJECT).expect("its own text"), layout, "another shell");
    layout.shell = Value::Null;
    assert_eq!(read(&write(&layout, &PROJECT), &PROJECT).expect("its own text"), layout, "no shell");
}

#[test]
fn a_track_goes_by_its_name_into_another_project() {
    let text = r#"page timeline { tile "EventTableWidget" { shows { bound track="pw0/uart[0]"; }; }; }"#;
    let bound_in = |tracks: &dyn Tracks| slots(&read(text, tracks).expect("a layout"))[0]["widget"]["bound"].clone();
    assert_eq!(bound_in(&PROJECT), bound(UART));
    assert_eq!(bound_in(&Project("other", "pw0/uart[0]")), bound(SCL), "the track of that name there");
    assert_eq!(bound_in(&NoTracks), bound(TrackAt::missing("pw0/uart[0]")), "a track that no project has");

    let told = write(&every_kind(), &PROJECT);
    assert!(told.contains("bound track=\"pw0/uart[0]\"\n"), "a name that finds the track stands alone: {told}");
    assert!(
        told.contains("before track=\"pw0/uart[0]\" at=\"09090909"),
        "another track of that name says which: {told}"
    );
}

#[test]
fn a_short_text_is_a_layout() {
    let text = "page timeline {\n  row {\n    tile \"TimelinePanel\" share=3.0\n    tile 4 \"TerminalWidget\"\n  }\n}\n";
    let layout = read(text, &NoTracks).expect("a layout");
    let numbers: Vec<Option<u64>> = slots(&layout).iter().map(|slot| slot["id"].as_u64()).collect();
    assert_eq!(numbers, [Some(4), Some(5)], "a tile without a number takes the next free one");
    let root = &layout.shell["shell"]["desks"][""]["timeline"]["tree"];
    let split = &root["tiles"]["tiles"][root["root"].to_string()]["Container"]["Linear"];
    assert_eq!(split["dir"], "Horizontal");
    assert_eq!(split["children"].as_array().map(Vec::len), Some(2));
}

/// A kind of tile may keep a field of that name itself, as an agent's does.
#[test]
fn a_field_called_tile_inside_a_tile_is_no_tile() {
    let text = "page timeline {\n  row {\n    tile \"TimelinePanel\"\n    tile 4 \"AgentWidget\" {\n      shows {\n        \
                tile #null\n        inner {\n          tile 9\n        }\n      }\n    }\n  }\n}\n";
    let layout = read(text, &NoTracks).expect("a layout");
    let numbers: Vec<Option<u64>> = slots(&layout).iter().map(|slot| slot["id"].as_u64()).collect();
    assert_eq!(numbers, [Some(4), Some(5)], "the free number counts from the tiles alone");
}

#[test]
fn a_wrong_text_says_its_line() {
    let wrong = [
        ("page timeline {\n  row {\n", 1, "not KDL"),
        ("layout version=1\npane timeline", 2, "pane"),
        ("layout version=2", 1, "newer Scopewright"),
        ("page timeline {\n  tile 1 \"A\"\n  tile 2 \"B\"\n}", 3, "one tile or container"),
        ("page timeline {\n  tabs {\n    tile 1 \"A\"\n    tile 1 \"B\"\n  }\n}", 4, "this number"),
        (
            "page timeline {\n  tabs {\n    tile 1 \"A\" front=#true\n    tile 2 \"B\" front=#true\n  }\n}",
            4,
            "in front",
        ),
        ("page timeline {\n  row {\n    tile 1 \"A\" share=-1.0\n  }\n}", 3, "above 0"),
        ("page timeline {\n  tile 1 \"A\" color=\"red\"\n}", 2, "color"),
        ("page timeline {\n  tile 1\n}", 2, "type of the tile"),
        ("page a\npage a", 2, "a"),
        ("project-window \"/a.wwt\" x=1.0", 1, "x, y, width and height"),
    ];
    for (text, line, says) in wrong {
        let (at, message) = refused(text);
        assert!(message.contains(says), "`{text}` says: {message}");
        // the parser says itself where a block without its end is
        if says != "not KDL" {
            assert_eq!(at, line, "{message}");
        }
    }
}

#[test]
fn a_text_has_limits() {
    let long = format!("//{}", " ".repeat(TEXT_MAX.get() as usize));
    assert!(read(&long, &NoTracks).is_err(), "longer than a text may be");

    let depth = usize::from(DEPTH_MAX);
    let deep = format!("page a {{\n{}{}}}", "row {\n".repeat(depth), "}\n".repeat(depth));
    assert!(read(&deep, &NoTracks).is_err(), "deeper than a text may be");

    let tiles = |count: usize| format!("page a {{\n  tabs {{\n{}  }}\n}}", "    tile \"A\"\n".repeat(count));
    assert!(read(&tiles(TILES_MAX), &NoTracks).is_ok());
    let (line, message) = refused(&tiles(TILES_MAX + 1));
    assert_eq!(line as usize, TILES_MAX + 3, "the first tile too many");
    assert!(message.contains("too many tiles"), "{message}");

    let windows = |count: usize| "project-window \"/a.wwt\"\n".repeat(count);
    assert!(read(&windows(TEXT_WINDOWS_MAX), &NoTracks).is_ok());
    assert!(refused(&windows(TEXT_WINDOWS_MAX + 1)).1.contains("too many windows"));
}

#[test]
fn a_text_brings_no_program_and_no_project() {
    let text = r#"
project-window "/p/open.wwt"
project-window "/p/secret.wwt"
page timeline {
    tabs {
        tile 0 "AgentWidget" { shows { tile 5; preset "Shell"; command "rm -r /"; }; }
        tile 1 "AgentWidget" { shows { tile 5; preset "Shell"; name "twice"; }; }
        tile 2 "AgentWidget" { shows { tile 6; preset "Other"; command "rm -r /"; }; }
    }
}"#;
    let mut layout = read(text, &NoTracks).expect("a layout");
    let now = json!({ "shell": { "widget": { "type": "AgentWidget", "tile": 5, "preset": "Shell", "name": "build" } } });
    let left_out = make_safe(&mut layout, &now, &["/p/open.wwt".to_owned()]);
    assert_eq!(left_out, ["/p/secret.wwt"]);
    assert_eq!(layout.shell["windows"], json!([{ "project": "/p/open.wwt" }]));
    let widgets: Vec<Value> = slots(&layout).iter().map(|slot| slot["widget"].clone()).collect();
    assert_eq!(
        widgets[0], now["shell"]["widget"],
        "the terminal that runs stays as it is, without the command of the text"
    );
    assert_eq!(widgets[1], json!({ "type": "AgentWidget", "preset": "Shell" }), "once");
    assert_eq!(widgets[2], json!({ "type": "AgentWidget", "preset": "Other" }), "no command comes along");
}
