//! The cards of the Agent panel (AI-38): one for each program, and one that goes on with the last conversation. They only
//! draw, and tell what was clicked.

use crate::sign::Sign;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, FontId, Galley, Layout, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
    pos2, vec2,
};
use std::sync::Arc;
use sw_agent::Preset;
use ve_theme::icons::{IconImage, ph};
use ve_theme::loading::Spinner;
use ve_theme::{Tip, Tokens, brand_font};

/// The room between two cards, points.
const GAP: f32 = 6.0;
/// The room inside a card, points: at its sides and its top.
const PAD: Vec2 = vec2(9.0, 9.0);
/// The least width of a tile; as many stand side by side as have it, points.
const TILE_WIDTH_MIN: f32 = 84.0;
/// The tiles in a row of a panel that is not wide.
const COLUMNS: usize = 2;
/// The side of the sign on a tile and on the card of the last one, points.
const TILE_SIGN: f32 = 24.0;
const LAST_SIGN: f32 = 20.0;
/// The side of the arrow on the card of the last one, points.
const ARROW: f32 = 14.0;
/// The least width of the card of the last one that has room for its arrow, points.
const ARROW_WIDTH_MIN: f32 = 200.0;
/// The strokes and the gaps of the edge of a tile that is off, points.
const DASH: f32 = 3.0;

/// How a program stands, in the words on its tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    /// It can start, or its tooltip says why not.
    Plain,
    /// One starts now.
    Starting,
    /// It is not on the PC; the page tells how to get it.
    Missing(&'static str),
    /// It starts on another PC, which the tile names.
    There,
    /// It starts on another PC, where `ssh` asks something first.
    Asks,
}

/// The tile of a program.
pub(super) struct Tile<'a> {
    pub(super) preset: Preset,
    pub(super) state: State,
    /// The other PC it starts on, short; `None` for this one.
    pub(super) pc: Option<&'a str>,
    /// Why it cannot start.
    pub(super) off: Option<&'a str>,
    /// What a click does.
    pub(super) does: String,
}

/// Lays out `text` in one line at most `width` wide, its end cut.
fn line(ui: &Ui, text: &str, (font, color): (FontId, Color32), width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// Draws the ground of a card at `rect`: raised and edged, in `hue` under the pointer; without a ground and with a dashed
/// edge when it is off.
fn ground(ui: &Ui, rect: Rect, response: &Response, (hue, is_on): (Color32, bool)) {
    let tokens = Tokens::of_ui(ui);
    let (colors, radius) = (&tokens.colors, tokens.radius.m);
    if !is_on {
        let edge = rect.shrink(tokens.stroke.thin / 2.0);
        let corners = [
            edge.left_top(),
            edge.right_top(),
            edge.right_bottom(),
            edge.left_bottom(),
            edge.left_top(),
        ];
        let stroke = Stroke::new(tokens.stroke.thin, colors.line_strong);
        ui.painter().extend(Shape::dashed_line(&corners, stroke, DASH, DASH));
        return;
    }
    let hover = ve_theme::motion::fade(ui, response.id.with("hover"), response.hovered());
    let fill = colors.surface_raised.lerp_to_gamma(colors.hover, hover);
    let edge = colors.line_strong.lerp_to_gamma(hue, hover);
    ui.painter().rect(rect, radius, fill, Stroke::new(tokens.stroke.thin, edge), StrokeKind::Inside);
    if ve_theme::shows_focus(response) {
        let ring = Stroke::new(tokens.stroke.thick, colors.focus);
        ui.painter().rect_stroke(rect, radius, ring, StrokeKind::Inside);
    }
}

/// Draws the tiles in rows of the same width; the program that was clicked.
pub(super) fn tiles(ui: &mut Ui, tiles: &[Tile<'_>]) -> Option<Preset> {
    let width = ui.available_width();
    let needs = |n: usize| (0..n).map(|at| if at == 0 { TILE_WIDTH_MIN } else { TILE_WIDTH_MIN + GAP }).sum::<f32>();
    let columns = if width < needs(tiles.len()) { COLUMNS } else { tiles.len() };
    let mut clicked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        for row in tiles.chunks(columns) {
            ui.columns(columns, |uis| {
                for (ui, tile) in uis.iter_mut().zip(row) {
                    if tile.ui(ui) {
                        clicked = Some(tile.preset);
                    }
                }
            });
        }
    });
    clicked
}

impl Tile<'_> {
    /// Draws the tile as wide as there is room; whether it was clicked.
    fn ui(&self, ui: &mut Ui) -> bool {
        let tokens = Tokens::of_ui(ui);
        let (body, small, gap) = (tokens.type_scale.body, tokens.type_scale.small, tokens.space.s);
        let height = 2.0f32.mul_add(PAD.y, TILE_SIGN) + gap + body.line_height + small.line_height;
        let is_on = self.off.is_none();
        let sense = if is_on { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        let name = self.preset.name();
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, is_on, name));
        if ui.is_rect_visible(rect) {
            let sign = Sign::of(self.preset, name);
            let hue = sign.color(&tokens);
            ground(ui, rect, &response, (hue, is_on));
            let inner = rect.shrink2(PAD);
            let (ink, text) = if is_on {
                (hue, tokens.colors.text)
            } else {
                (tokens.colors.off, tokens.colors.text_muted)
            };
            sign.paint(ui, Rect::from_min_size(inner.min, Vec2::splat(TILE_SIGN)), ink);
            let at = inner.min + vec2(0.0, TILE_SIGN + gap);
            let title = line(ui, name, (brand_font(ui.ctx(), body.size), text), inner.width());
            ui.painter().galley(at, title, text);
            self.state_ui(ui, Rect::from_min_max(at + vec2(0.0, body.line_height), inner.max));
        }
        let response = Tip::new(format!("Start {name}")).text(self.does.as_str()).off_because(self.off).show(response);
        if let State::Missing(page) = self.state {
            get(ui, rect.shrink2(PAD), (name, page), self.pc);
        }
        is_on && response.clicked()
    }

    /// Draws the state in the line under the name.
    fn state_ui(&self, ui: &mut Ui, rect: Rect) {
        let tokens = Tokens::of_ui(ui);
        let colors = &tokens.colors;
        let on = self.pc.map(|pc| format!("on {pc}")).unwrap_or_default();
        let (text, color) = match self.state {
            State::Plain => return,
            State::Starting => ("starting", colors.status.info.solid),
            State::Missing(_) => ("not found", colors.warn),
            State::There => (on.as_str(), colors.text_muted),
            State::Asks => ("ssh asks in the tile", colors.text_muted),
        };
        let mut at = rect.min;
        if self.state == State::Starting {
            let side = tokens.type_scale.small.size;
            let dot = Rect::from_min_size(pos2(at.x, rect.center().y - side / 2.0), Vec2::splat(side));
            let mut spot = ui.new_child(UiBuilder::new().max_rect(dot));
            spot.add(Spinner::small().size(side).waiting_for(format!("{} starts", self.preset.name())));
            at.x = dot.right() + tokens.space.xs;
        }
        let color = tokens.legible(color, colors.surface_raised);
        let words = line(ui, text, (tokens.type_scale.small.font_id(), color), rect.right() - at.x);
        ui.painter().galley(at, words, color);
    }
}

/// Draws the way to the `page` that tells how to install `name`, in the corner of its tile's `inner`; `pc` is the other PC it is
/// missing on.
fn get(ui: &mut Ui, inner: Rect, (name, page): (&str, &str), pc: Option<&str>) {
    let corner = UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(egui::Align::Min));
    let mut corner = ui.new_child(corner);
    // Not the link's own colour: that is the app's red, which stands for trouble here.
    let color = Tokens::of_ui(&corner).colors.text;
    let link = corner.link(egui::RichText::new("Get it").small().underline().color(color));
    let label = format!("How to install {name}");
    link.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, label.as_str()));
    let then = match pc {
        Some(pc) => format!("Install it on {pc}, then look again there"),
        None => "The panel looks again when you come back".to_owned(),
    };
    let does = format!("Opens {page} in your browser. {then}");
    if Tip::new(label.as_str()).text(does).show(link).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
    }
}

/// The card that goes on with the last conversation.
pub(super) struct GoOn<'a> {
    pub(super) preset: Preset,
    /// Its folder or its PC, short.
    pub(super) place: &'a str,
    /// What it goes on with, whole.
    pub(super) whole: &'a str,
    /// Why it cannot.
    pub(super) off: Option<&'a str>,
}

impl GoOn<'_> {
    /// Draws the card as wide as there is room; whether it was clicked.
    pub(super) fn ui(&self, ui: &mut Ui) -> bool {
        let tokens = Tokens::of_ui(ui);
        let colors = &tokens.colors;
        let (body, small) = (tokens.type_scale.body, tokens.type_scale.small);
        let is_on = self.off.is_none();
        let height = 2.0f32.mul_add(PAD.y, body.line_height + small.line_height);
        let sense = if is_on { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        let label = format!("Go on with {}", self.preset.name());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, is_on, label.as_str()));
        if ui.is_rect_visible(rect) {
            let sign = Sign::of(self.preset, self.preset.name());
            let hue = sign.color(&tokens);
            ground(ui, rect, &response, (hue, is_on));
            let (ink, text) = if is_on {
                (hue, colors.text)
            } else {
                (colors.off, colors.text_muted)
            };
            let mut inner = rect.shrink2(PAD);
            sign.paint(
                ui,
                Rect::from_center_size(pos2(inner.left() + LAST_SIGN / 2.0, inner.center().y), Vec2::splat(LAST_SIGN)),
                ink,
            );
            inner.min.x += LAST_SIGN + tokens.space.m;
            if rect.width() >= ARROW_WIDTH_MIN {
                let arrow = Rect::from_center_size(pos2(inner.right() - ARROW / 2.0, inner.center().y), Vec2::splat(ARROW));
                IconImage::new(ph::ARROW_RIGHT)
                    .size(ARROW)
                    .ink(colors.text_muted)
                    .paint(ui.painter(), &tokens, arrow);
                inner.max.x = arrow.left() - tokens.space.s;
            }
            self.words(ui, inner, text);
        }
        let does = format!("Opens the tile it ran in and goes on with its conversation: {}", self.whole);
        let response = Tip::new(label).text(does).off_because(self.off).show(response);
        is_on && response.clicked()
    }

    /// Draws the two lines of words into `inner`.
    fn words(&self, ui: &Ui, inner: Rect, text: Color32) {
        let tokens = Tokens::of_ui(ui);
        let (body, small) = (tokens.type_scale.body, tokens.type_scale.small);
        let parts = [
            ("Go on with ", body.font_id()),
            (self.preset.name(), brand_font(ui.ctx(), body.size)),
        ];
        let first = words_of(ui, &parts, text, inner.width());
        ui.painter().galley(inner.min, first, text);
        let muted = tokens.legible(tokens.colors.text_muted, tokens.colors.surface_raised);
        let second = line(ui, self.place, (small.font_id(), muted), inner.width());
        ui.painter().galley(inner.min + vec2(0.0, body.line_height), second, muted);
    }
}

/// Lays out `parts`, each in its font, in one line at most `width` wide, its end cut.
pub(super) fn words_of(ui: &Ui, parts: &[(&str, FontId)], color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for (text, font) in parts {
        job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
    }
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// The place of a galley as high as `height` in the middle of `rect`, from its left.
pub(super) fn left_middle(rect: Rect, height: f32) -> Pos2 {
    pos2(rect.left(), rect.center().y - height / 2.0)
}
