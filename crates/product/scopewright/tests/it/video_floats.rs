//! What a tile floats beyond itself, a card or a menu, is seen by whom the tile is seen: it is grey on the pictures and the films
//! of everybody else (AI-34, PLAT-82).

use egui::{Area, Color32, Id, Order, Pos2, Rect, Sense, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use eventfull_export_video::MovieFrame;
use std::path::Path;
use std::sync::Arc;
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::TileNumber;
use sw_api::sw_layouts_api::{TileStepOwned, WidgetPlace};
use sw_api::sw_picture_api::SubjectOwned;
use ve_app::prelude::{Context, Widget};

use crate::keep::{FRAMES_MAX, until};
use crate::lasso::{give, screens};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::ui::app_on;
use crate::video_live::{
    App, BLUE, GREY, HOW, Paint, RED, RED_PAINT, Shows, agent, area, arrange, film_as, go_on, open, part, part_of, pictures, put, stop,
};
use crate::video_private::starts;

const GREEN: Color32 = Color32::from_rgb(30, 170, 30);

/// The size of a card, in points.
const CARD: egui::Vec2 = vec2(120.0, 100.0);

/// The address the terminal shows, which its card says whole.
const ADDRESS: &str = "https://example.org/a/private/address/that/is/long/enough/for/a/card/beside/the/tile";

/// How many places down from the top of the terminal the pointer looks for the address, 6 points apart.
const PLACES_MAX: u8 = 20;

/// A tile everybody sees whose card lies beside it, on its neighbour at the left.
#[derive(serde::Serialize, serde::Deserialize)]
struct Carded;

#[typetag::serde]
impl Widget for Carded {
    fn init(&mut self, _cx: &Context) {}

    fn base_title(&self) -> &'static str {
        "Seen"
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: Id) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, GREEN);
        card(ui.ctx(), pos2(all.left() - CARD.x - 20.0, all.center().y), GREEN);
    }
}

/// Floats a card of `colour` at `at`.
fn card(ctx: &egui::Context, at: Pos2, colour: Color32) {
    let area = Area::new(Id::unique(("card", colour))).order(Order::Foreground).fixed_pos(at).fade_in(false);
    area.show(ctx, |ui| {
        let (card, _) = ui.allocate_exact_size(CARD, Sense::hover());
        ui.painter().rect_filled(card, 0.0, colour);
    });
}

/// The app with the terminal of another agent, a red tile and [Carded] side by side, the agent's own terminal behind the red
/// one: the red tile.
fn app(folder: &Path) -> (TestSession, App, TileNumber) {
    let session = on_files(folder);
    let mut h = app_on(session.clone());
    let own = open(&mut h, &session, Box::new(AgentWidget::default()));
    starts(&mut h, folder, "own", "");
    let red = open(&mut h, &session, Paint::new(Shows::Red));
    arrange(&mut h, &session, put(own, WidgetPlace::Tab, red));
    arrange(&mut h, &session, TileStepOwned::Front(red));
    let private = open(&mut h, &session, Box::new(AgentWidget::default()));
    arrange(&mut h, &session, put(private, WidgetPlace::Left, red));
    let seen = open(&mut h, &session, Box::new(Carded));
    arrange(&mut h, &session, put(seen, WidgetPlace::Beside, red));
    arrange(&mut h, &session, TileStepOwned::Front(red));
    // once the tile has its width: a terminal made narrow may move its first line out of sight
    starts(&mut h, folder, "painted", &format!("\\033[2J\\033[H{ADDRESS}\\n"));
    until(&mut h, "the address", |h| screens(h).contains("example.org"));
    (session, h, red)
}

/// The part of the pixels of `frame` that is grey where `on` lies in the window, on a film around `middle`.
fn grey_at(frame: &MovieFrame, on: Rect, middle: Pos2) -> f64 {
    let scale = f32::from(HOW.scale.get()) / 100.0;
    let [width, height] = frame.size.map(|side| side as usize);
    let at = |point: Pos2| (point - middle) * scale + vec2(width as f32, height as f32) / 2.0;
    let (from, to) = (at(on.min), at(on.max));
    let rows = from.y.max(0.0) as usize..(to.y.max(0.0) as usize).min(height);
    let columns = (from.x.max(0.0) as usize * 4)..((to.x.max(0.0) as usize).min(width) * 4);
    let pixels: Vec<u8> = rows.flat_map(|row| &frame.rgba[row * width * 4..][columns.clone()]).copied().collect();
    assert!(!pixels.is_empty(), "{on} is on the film");
    part_of(&pixels, GREY)
}

/// Where the red tile is.
fn red_paint(h: &App) -> Rect {
    h.get_by_label(RED_PAINT).rect().shrink(4.0)
}

/// Moves the pointer down the right end of the terminal's rows until the card of the address shows; where that is. Which row the
/// address begins in depends on when the terminal took the size of its tile.
fn link_card(h: &mut App) -> Rect {
    let terminal = h.get_by_label("Terminal").rect();
    for down in 1..=PLACES_MAX {
        h.hover_at(pos2(terminal.right() - 40.0, terminal.top() + 6.0 * f32::from(down)));
        // a card comes some frames after the pointer
        for _ in 0..FRAMES_MAX {
            h.step();
            if let Some(card) = h.query_by_label(ADDRESS) {
                return card.rect();
            }
        }
    }
    panic!("no card; the terminal shows {}", screens(h));
}

/// The card of an address in a terminal, under the pointer, lies over the tile beside it.
#[test]
fn the_link_card_of_another_terminal_is_on_no_film_and_the_card_of_a_seen_tile_is() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, red) = app(folder.path());
    let agent = agent(&session);
    let held = area(&session, red_paint(&h));
    let own = session.commands().agents().seats().first().expect("it runs").tile;
    session.commands().give_area(held.id(), own).expect("the agent gets it");

    let card = link_card(&mut h);
    let (on_red, middle) = (card.intersect(red_paint(&h)), red_paint(&h).center());
    assert!(on_red.is_positive(), "it lies over the red tile: {card:?}");

    let films = [SubjectOwned::Tile(red), SubjectOwned::Area(held.id())].map(|what| film_as(&mut h, &session, &agent, (what, HOW)));
    let [tile, area] = films.map(|film| {
        go_on(&mut h, &session, film, 3);
        assert!(h.query_by_label(ADDRESS).is_some(), "it is still there");
        stop(&mut h, &session, film);
        pictures(&session, film)
    });
    for (what, frames) in [("tile", &tile), ("area", &area)] {
        for (n, frame) in frames.iter().enumerate() {
            let [red, grey, green] = [RED, GREY, GREEN].map(|colour| part(frame, colour));
            assert!(grey > 0.005, "picture {n} of the {what} is grey there: {grey}");
            // but for the soft edges of a film
            let hidden = grey_at(frame, on_red.shrink(4.0), middle);
            assert!(hidden > 0.999, "picture {n} of the {what} shows the card: {hidden} of it is grey");
            assert!(red > 0.3, "picture {n} of the {what} shows the tile: {red}");
            // a film of the tile has nothing that floats over it, whose ever it is
            assert_eq!(green > 0.01, what == "area", "picture {n} of the {what}: {green} of the card of the seen tile");
        }
    }
}

/// What no tile says is its own may tell of the terminal beside it.
#[test]
fn a_card_nobody_owns_is_grey_on_an_area_given_to_an_agent() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, _) = app(folder.path());
    let on = red_paint(&h);
    let at = on.left_top() + vec2(20.0, 20.0);
    h.ctx.on_end_pass("card", Arc::new(move |ui| card(ui, at, BLUE)));
    h.run_steps(3);
    let (_, pixels) = give(&mut h, &session, (on, 0));
    let [red, blue, grey, green] = [RED, BLUE, GREY, GREEN].map(|colour| part_of(&pixels, colour));
    assert!(red > 0.3, "the area: {red}");
    assert!(blue < 0.0005, "the card: {blue}");
    assert!(grey > 0.01, "it is grey: {grey}");
    assert!(green > 0.01, "the card of the seen tile is there: {green}");
}
