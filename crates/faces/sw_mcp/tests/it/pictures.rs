//! A picture through MCP (AI-33): an image beside the JSON, what is on it cut to the reply's limit.

use crate::{Bench, text};
use rmcp::model::CallToolResult;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_api::sw_api_types::{PICTURE_WIDGETS_MAX, PictureAboutOwned, PictureRect, RoleOwned, SourceRefOwned, TileNumber, WidgetSeenOwned};
use sw_api::sw_layouts_api::{PANEL_LANE_SPAN_DEFAULT, PanelLaneLook, PanelLaneOwned, PanelLaneScale, TileSize};
use sw_api::sw_picture_api::{PICTURE_BYTES_MAX, PictureOwned, PictureSize};
use sw_commands::{Desk, DeskKey, FakePhotographer, HandsOn, PanelLaneLink, TileHere, TileSeen, TilesTold};
use sw_layouts::tiles::{Axis, Node, Part, TileWindow, Tiles, WindowNumber};
use sw_settings::{McpSettings, ReplySize};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Percent};

const RECT: PictureRect = PictureRect { x: 1, y: 2, width: 30, height: 4 };

fn list<T, const MAX: usize>(all: Vec<T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(all).expect("under the limit")
}

fn words<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// A picture of `widgets` buttons whose file is `png`.
fn picture(widgets: usize, png: Vec<u8>) -> PictureOwned {
    let button = WidgetSeenOwned {
        kind: words("Button"),
        name: words("Record"),
        value: words(""),
        rect: RECT,
        is_enabled: true,
    };
    PictureOwned {
        size: PictureSize {
            width: 40,
            height: 20,
            scale: Percent::new(50),
            length: Bytes::new(u32::try_from(png.len()).expect("short")),
        },
        about: PictureAboutOwned {
            title: words("Timeline"),
            widgets: list(vec![button; widgets]),
            widgets_left_out: Count::new(0),
            timelines: list(Vec::new()),
            blanked: list(Vec::new()),
        },
        png: list(png),
    }
}

/// Lets `bench` show one tile of its project, of which every picture is `picture`.
fn showing(bench: &Bench, picture: PictureOwned) -> Arc<FakePhotographer> {
    let tile = TileSeen {
        tile: TileNumber(1),
        project: Some(bench.commands.focused()),
        title: "Timeline".to_owned(),
        terminal: None,
        is_shown: true,
    };
    let app = FakePhotographer::new(vec![tile], picture);
    bench.commands.use_photographer(app.clone());
    app
}

/// Lets `bench` show a tile, for the worked calls of the guide.
pub(crate) fn shown(bench: &Bench) {
    showing(bench, picture(1, vec![1]));
}

/// Lets `bench` show the timeline and the events beside each other, for the worked calls that arrange them.
pub(crate) fn tiled(bench: &Bench) {
    let project = bench.commands.focused();
    let here = |tile, title: &str| TileHere {
        seen: TileSeen {
            tile,
            project: Some(project),
            title: title.to_owned(),
            terminal: None,
            is_shown: true,
        },
        widget: None,
        size: Some(TileSize { width: 640, height: 480 }),
    };
    let (timeline, events) = (TileNumber(1), TileNumber(2));
    let parts = [timeline, events].map(|tile| Part { weight: 1.0, node: Node::one(tile) });
    let root = Node::Split { axis: Axis::Row, parts: parts.into() };
    let desk = Desk {
        key: DeskKey { session: project, page: "timeline".to_owned() },
        is_shown: true,
        tiles: Tiles {
            windows: vec![TileWindow { root: Some(root), ..TileWindow::empty(WindowNumber::MAIN) }],
        },
        hands: HandsOn::default(),
    };
    let tiles = vec![here(timeline, "Timeline"), here(events, "Events")];
    let _app = bench.commands.use_fake_tiler(TilesTold { tiles, desks: vec![desk] });
}

/// Lets `bench` show the small lane "Current" in tile 1 for as long as the link is held, for the worked calls on lanes.
pub(crate) fn laned(bench: &Bench) -> Arc<PanelLaneLink> {
    let link = bench.commands.panel_lane();
    link.tell(PanelLaneOwned {
        tile: TileNumber(1),
        name: words("Current"),
        source: SourceRefOwned { role: RoleOwned(words("pw0")), path: words("meter.reading") },
        field: Some(words("current")),
        unit: Some(words("A")),
        look: PanelLaneLook { span: PANEL_LANE_SPAN_DEFAULT, scale: PanelLaneScale::FromZero },
        state: words("live"),
        newest: None,
        extremes: None,
    });
    link
}

fn take() -> Value {
    json!({ "path": "picture.take", "args": { "what": { "Tile": 1 }, "scale": "50 %" } })
}

/// The base64 text and the type of the image in `result`.
fn image(result: &CallToolResult) -> Option<(&str, &str)> {
    let image = result.content.iter().find_map(|block| block.as_image())?;
    Some((&image.data, &image.mime_type))
}

#[tokio::test(start_paused = true)]
async fn a_picture_is_an_image_beside_what_is_on_it() {
    let bench = Bench::new().await;
    showing(&bench, picture(1, b"\x89PNG".to_vec()));
    let result = bench.call("query", take()).await;
    assert_eq!(image(&result), Some(("iVBORw==", "image/png")));
    let told: Value = serde_json::from_str(&text(&result)).expect("JSON");
    assert_eq!(told["Ok"]["about"]["widgets"][0]["name"], "Record", "{told}");
    assert_eq!(told["Ok"]["size"]["width"], 40, "{told}");
    assert!(!told.to_string().contains("137"), "the bytes are not in the text: {told}");
}

/// The biggest picture passes, though it is over the reply's limit, and the list of a full window is cut to that.
#[tokio::test(start_paused = true)]
async fn the_text_keeps_the_reply_limit_and_the_image_its_own() {
    let reply_max = ReplySize::new(8 * 1024);
    let bench = Bench::with(McpSettings { reply_max, ..McpSettings::default() }).await;
    showing(&bench, picture(PICTURE_WIDGETS_MAX, vec![0; PICTURE_BYTES_MAX]));
    let result = bench.call("query", take()).await;
    let (data, _) = image(&result).expect("the image");
    assert_eq!(data.len(), PICTURE_BYTES_MAX.div_ceil(3) * 4);
    let text = text(&result);
    assert!(text.len() <= 8 * 1024, "{} bytes", text.len());
    let told: Value = serde_json::from_str(&text).expect("JSON");
    let about = &told["Ok"]["about"];
    let listed = about["widgets"].as_array().expect("a list").len();
    assert!(listed > 0, "{told}");
    let left_out = about["widgets_left_out"].to_string();
    assert!(
        left_out.contains(&(PICTURE_WIDGETS_MAX - listed).to_string()),
        "{listed} listed, {left_out} left out"
    );
}

#[tokio::test(start_paused = true)]
async fn why_there_is_no_picture_is_text_alone() {
    let bench = Bench::new().await;
    showing(&bench, picture(1, vec![1]));
    let unknown = json!({ "path": "picture.take", "args": { "what": { "Tile": 9 }, "scale": "50 %" } });
    let result = bench.call("query", unknown).await;
    assert_eq!(image(&result), None);
    assert!(text(&result).contains("UnknownTile"), "{}", text(&result));
}

#[tokio::test(start_paused = true)]
async fn a_batch_takes_no_picture() {
    let bench = Bench::new().await;
    let app = showing(&bench, picture(1, vec![1]));
    let answer = bench.ok("batch", json!({ "calls": [take()] })).await;
    assert!(answer["failed"]["error"].as_str().expect("text").contains("batch"), "{answer}");
    assert!(app.wanted().is_empty(), "none is taken");
}

/// `query` never opens the question a window's picture asks; `execute` waits for it.
#[tokio::test(start_paused = true)]
async fn the_window_is_not_for_query() {
    let bench = Bench::new().await;
    let app = showing(&bench, picture(1, vec![1]));
    let refused = bench.error("query", json!({ "path": "picture.window", "args": { "scale": "100 %" } })).await;
    assert!(refused.contains("execute"), "{refused}");
    assert!(bench.pending().await.is_empty() && app.wanted().is_empty());
}
