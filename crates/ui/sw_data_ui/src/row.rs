//! The lines of the list: the head of a group, an entry, and a faint line.

use crate::acts::Act;
use crate::list::{Draw, Kind};
use crate::picks::Way;
use egui::{Align, Color32, FontId, Layout, Rect, Response, RichText, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use sw_api::sw_api_types::DataPathOwned;
use ve_theme::icons::{IconImage, ph};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Count;
use ww_si::units::Item;

/// The height of every line, so that a long list finds the ones in view by their number.
const HEIGHT_POINTS: f32 = 26.0;
/// The side of a sign.
const ICON_POINTS: f32 = 16.0;
/// The room a name keeps however long the fact beside it is.
const NAME_POINTS_MIN: f32 = 60.0;

/// A word that warns of an entry, with its sentence.
pub(crate) struct Mark {
    pub(crate) word: &'static str,
    pub(crate) tone: Tone,
    pub(crate) about: String,
}

impl Mark {
    pub(crate) fn new(word: &'static str, tone: Tone, about: impl Into<String>) -> Self {
        Self { word, tone, about: about.into() }
    }
}

/// An entry as its line shows it.
pub(crate) struct Line {
    pub(crate) path: DataPathOwned,
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) fact: String,
    pub(crate) marks: Vec<Mark>,
}

/// The head of a group.
pub(crate) struct Head<'a> {
    pub(crate) title: &'a str,
    pub(crate) kind: Option<Kind>,
    pub(crate) count: Count<Item, u64>,
    pub(crate) is_open: bool,
}

/// Draws `head` with its `plus` at the right: whether it was turned, and what the "+" asks.
pub(crate) fn head(ui: &mut Ui, head: &Head<'_>, plus: Option<(Act, ActionButton)>) -> (bool, Option<Act>) {
    let tokens = ui.tokens();
    let holds = head.count.get().to_string();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT_POINTS), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, tokens.radius.s, tokens.colors.hover);
    }
    let mut inside = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(tokens.space.s, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    inside.spacing_mut().item_spacing.x = tokens.space.s;
    let caret = if head.is_open { ph::CARET_DOWN } else { ph::CARET_RIGHT };
    inside.add(IconImage::new(caret).size(ICON_POINTS * 0.75).ink(tokens.colors.text_muted));
    if let Some(kind) = head.kind {
        inside.add(IconImage::new(kind.icon()).size(ICON_POINTS).ink(kind.colour(&tokens)));
    }
    let mut added = None;
    inside.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if let Some((act, button)) = plus
            && ui.add(button).clicked()
        {
            added = Some(act);
        }
        let count = RichText::new(holds.as_str()).font(tokens.type_scale.monospace.font_id());
        ui.add(egui::Label::new(count.color(tokens.colors.text_muted)).selectable(false));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let title = RichText::new(head.title).color(tokens.colors.title);
            ui.add(egui::Label::new(title).selectable(false).truncate());
        });
    });
    let named = format!("{}, {holds}", head.title);
    response.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, head.is_open, &named));
    let does = if head.is_open {
        "Click to fold it"
    } else {
        "Click to show what is in it"
    };
    let turned = Tip::new(head.title).value(holds).text(does).show(response).clicked();
    (turned, added)
}

/// A line that is no entry: what goes there, a key. It keeps the height of an entry's line.
pub(crate) fn faint(ui: &mut Ui, text: &str) -> Response {
    let tokens = ui.tokens();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT_POINTS), Sense::hover());
    let inside = rect.with_min_x(rect.left() + indent(&tokens));
    let text = RichText::new(text).font(tokens.type_scale.caption.font_id()).color(tokens.colors.text_muted);
    ui.put(inside, |ui: &mut Ui| {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(text).selectable(false).truncate())
        })
        .inner
    })
}

/// Where the names begin: under the title of their group.
fn indent(tokens: &Tokens) -> f32 {
    tokens.space.s * 3.0 + ICON_POINTS * 0.75
}

/// What a click on a line, or in its menu, does.
#[derive(Default)]
pub(crate) struct Clicked {
    /// The line it picks, and how; none where the line is picked already and stays so.
    pub(crate) pick: Option<(DataPathOwned, Way)>,
    /// What it does with the entries picked: a double click opens, and the menu offers the rest.
    pub(crate) act: Option<Act>,
}

/// Draws those of `lines` that are in view, with the room of the others.
pub(crate) fn lines(ui: &mut Ui, lines: &[Line], draw: &Draw<'_>) -> Option<Clicked> {
    let mut clicked = None;
    let width = ui.available_width();
    // a list has fewer lines than a float counts exactly
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT_POINTS * lines.len() as f32), Sense::hover());
    let in_view = ui.clip_rect();
    let mut top = rect.top();
    for line in lines {
        let place = Rect::from_min_size(pos2(rect.left(), top), vec2(width, HEIGHT_POINTS));
        top += HEIGHT_POINTS;
        let is_picked = draw.picks.has(line.path.0.as_str());
        if draw.reveals && draw.picks.is_main(line.path.0.as_str()) {
            ui.scroll_to_rect(place, None);
        }
        if !place.intersects(in_view) {
            continue;
        }
        let response = entry(ui, place, line, is_picked);
        // what its menu does is done to what is picked, so a line that is not picked is picked by it
        let alone = (!is_picked).then(|| (line.path.clone(), Way::Alone));
        if response.clicked() || response.double_clicked() {
            let way = Way::of(ui.input(|input| input.modifiers));
            let act = (response.double_clicked() && way == Way::Alone).then_some(Act::Open);
            clicked = Some(Clicked { pick: Some((line.path.clone(), way)), act });
        } else if let Some(act) = menu(&response, &line.path, draw) {
            clicked = Some(Clicked { pick: alone, act: Some(act) });
        } else if response.secondary_clicked() {
            clicked = Some(Clicked { pick: alone, act: None });
        }
    }
    clicked
}

/// The menu of the line `response` of the entry at `path`: all that can be done with it, each that is off with why.
fn menu(response: &Response, path: &DataPathOwned, draw: &Draw<'_>) -> Option<Act> {
    let mut chosen = None;
    response.context_menu(|ui| {
        for act in Act::ENTRY.into_iter().chain([Act::Details]) {
            let off = (draw.off)(act, path);
            let item = ui.add_enabled(off.is_none(), egui::Button::new(act.label()));
            if Tip::new(act.label()).text(act.help()).off_because(off).show(item).clicked() {
                chosen = Some(act);
                ui.close();
            }
        }
        (draw.more)(ui, path);
    });
    chosen
}

/// Draws `line` in `rect`: its sign, its name cut to the room, then its marks and its fact at the right.
fn entry(ui: &Ui, rect: Rect, line: &Line, is_picked: bool) -> Response {
    let tokens = Tokens::of_ui(ui);
    let response = ui.interact(rect, ui.scope_id().with(line.path.0.as_str()), Sense::click());
    let fill = if is_picked {
        tokens.colors.selection
    } else if response.hovered() {
        tokens.colors.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, tokens.radius.s, fill);
    if is_picked {
        let edge = Rect::from_min_max(rect.min, pos2(rect.left() + tokens.stroke.thick, rect.bottom()));
        painter.rect_filled(edge, tokens.radius.s, tokens.colors.primary);
    }
    let under = if is_picked {
        tokens.colors.selection
    } else {
        tokens.colors.surface
    };
    let left = rect.left() + indent(&tokens);
    let sign = Rect::from_min_size(pos2(left, rect.top()), vec2(ICON_POINTS, rect.height()));
    let ink = tokens.legible(line.kind.colour(&tokens), under);
    IconImage::new(line.kind.icon()).size(ICON_POINTS).ink(ink).paint(&painter, &tokens, sign);
    let from = sign.right() + tokens.space.s;
    let mut right = rect.right() - tokens.space.s;
    let caption = tokens.type_scale.caption.font_id();
    let mut put = |text: &str, font: FontId, ink: Color32| {
        let galley = painter.layout_no_wrap(text.to_owned(), font, ink);
        if right - galley.size().x < from + NAME_POINTS_MIN {
            return;
        }
        right -= galley.size().x;
        painter.galley(pos2(right, rect.center().y - galley.size().y / 2.0), galley, ink);
        right -= tokens.space.s;
    };
    for mark in &line.marks {
        put(mark.word, caption.clone(), tokens.legible(mark.tone.ink(&tokens), under));
    }
    put(&line.fact, caption.clone(), tokens.legible(tokens.colors.text_muted, under));
    let text = tokens.legible(tokens.colors.text, under);
    let mut job = egui::text::LayoutJob::simple_singleline(line.name.clone(), tokens.type_scale.body.font_id(), text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - from).max(0.0));
    let galley = painter.layout_job(job);
    painter.galley(pos2(from, rect.center().y - galley.size().y / 2.0), galley, text);
    say(response, line, is_picked)
}

/// Names the line for a screen reader and a test, and puts its card on hover.
fn say(response: Response, line: &Line, is_picked: bool) -> Response {
    let words = line.marks.iter().map(|mark| mark.word);
    let named = [line.name.as_str(), line.fact.as_str()].into_iter().chain(words).collect::<Vec<_>>().join(", ");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_picked, &named));
    let mut text = String::from(
        "Click to see where it came from; double-click to open it; right-click for all that can be done with it. Ctrl+click \
         picks one more, Shift+click all up to it: Run a step takes several tables.",
    );
    for mark in &line.marks {
        text.push_str(&format!("\n{}: {}.", mark.word, mark.about));
    }
    Tip::new(line.name.as_str()).value(line.fact.as_str()).text(text).show(response)
}
