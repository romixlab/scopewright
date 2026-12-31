//! The fields of a packet: layers that fold, each row linked with its bytes.

use crate::fields::Fields;
use crate::selected::{Look, link};
use egui::collapsing_header::paint_default_icon;
use egui::{Button, Response, RichText, Role, ScrollArea, Sense, Ui, WidgetInfo, vec2};
use sw_net_api::{PacketDetailOwned, PacketRowKind, PacketRowOwned};
use ve_basics::hover_link;
use ve_theme::{Tip, Tokens, UiExt as _};

/// How far each level is moved in, in points.
const INDENT: f32 = 16.0;

/// What of a row folds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    /// Nothing lies within it.
    Nothing,
    Open,
    /// Folded away; whether something wrong lies within it.
    Shut {
        is_damaged: bool,
    },
}

/// Draws the tree of `detail` as `look` has it. A click chooses a row, and the bytes scroll to its own.
pub(crate) fn draw(ui: &mut Ui, detail: &PacketDetailOwned, look: &mut Look, fields: &Fields) {
    look.lit = None;
    ScrollArea::both().id_salt("packet tree").auto_shrink(false).show(ui, |ui| {
        for at in open_rows(detail, look) {
            let Some(row) = detail.rows.get(at) else { continue };
            let answer = ui.push_id(at, |ui| draw_row(ui, detail, (at, row), look)).inner;
            if hover_link(ui, link(detail, at), &answer) {
                look.lit = Some(at);
            }
            if look.chosen == Some(at) && look.reveals_row {
                answer.scroll_to_me(None);
                look.reveals_row = false;
            }
            answer.context_menu(|ui| copies(ui, row, fields));
            if answer.clicked() {
                look.choose_in_bytes(at);
            }
        }
        if !detail.is_whole {
            ui.muted_label("The packet has fields past the most that are shown.");
        }
    });
}

/// The rows that no folded one hides, by their places.
fn open_rows(detail: &PacketDetailOwned, look: &Look) -> Vec<usize> {
    let mut hidden_below = None;
    let mut open = Vec::new();
    for (at, row) in detail.rows.iter().enumerate() {
        let depth = row.depth.get();
        if hidden_below.is_some_and(|above| depth > above) {
            continue;
        }
        hidden_below = look.folded.contains(row.name.as_str()).then_some(depth);
        open.push(at);
    }
    open
}

/// What of the row `at` folds.
fn fold_of(detail: &PacketDetailOwned, at: usize, look: &Look) -> Fold {
    let Some(row) = detail.rows.get(at) else { return Fold::Nothing };
    let depth = row.depth.get();
    let mut within = detail.rows.iter().skip(at + 1).take_while(|inner| inner.depth.get() > depth).peekable();
    if row.name.is_empty() || row.kind == PacketRowKind::Trouble || within.peek().is_none() {
        return Fold::Nothing;
    }
    if look.folded.contains(row.name.as_str()) {
        Fold::Shut {
            is_damaged: within.any(|inner| inner.kind == PacketRowKind::Trouble),
        }
    } else {
        Fold::Open
    }
}

/// The row `at`: the triangle that folds what lies within it, and what it says.
fn draw_row(ui: &mut Ui, detail: &PacketDetailOwned, (at, row): (usize, &PacketRowOwned), look: &mut Look) -> Response {
    let fold = fold_of(detail, at, look);
    let line = ui.horizontal(|ui| {
        ui.add_space(INDENT * f32::from(row.depth.get()));
        let size = vec2(ui.spacing().icon_width, ui.spacing().icon_width);
        if fold == Fold::Nothing {
            ui.add_space(size.x);
        } else if triangle(ui, row, fold == Fold::Open, size).clicked() {
            let name = row.name.as_str();
            if !look.folded.remove(name) {
                look.folded.insert(name.to_owned());
            }
        }
        ui.selectable_label(look.chosen == Some(at), text(ui, row, fold))
    });
    Tip::new(row.label.as_str()).text(about(row)).show(line.inner)
}

/// The triangle before `row`.
fn triangle(ui: &mut Ui, row: &PacketRowOwned, is_open: bool, size: egui::Vec2) -> Response {
    let (_, icon) = ui.allocate_exact_size(size, Sense::click());
    let name = format!("Rows of {}", row.label.as_str());
    icon.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, is_open, &name));
    paint_default_icon(ui, if is_open { 1.0 } else { 0.0 }, &icon);
    let about = "A click shows or hides what lies within it, in every packet.";
    Tip::new(name.as_str()).text(about).show(icon)
}

/// What `row` says.
fn text(ui: &Ui, row: &PacketRowOwned, fold: Fold) -> RichText {
    let label = row.label.as_str();
    let crit = Tokens::of_ui(ui).colors.crit;
    if fold == (Fold::Shut { is_damaged: true }) {
        return RichText::new(format!("{label} (damaged within)")).strong().color(crit);
    }
    match row.kind {
        PacketRowKind::Layer => RichText::new(label).strong(),
        PacketRowKind::Trouble => RichText::new(format!("damaged: {label}")).color(crit),
        _ if row.value.is_empty() => RichText::new(label),
        // a row is one line high, a comment may have several
        _ => RichText::new(format!("{label}: {}", row.value.as_str().replace('\n', " "))),
    }
}

/// What the tip over `row` says: its name in filters, where it stands, what a click does.
fn about(row: &PacketRowOwned) -> String {
    let name = if row.name.is_empty() {
        String::new()
    } else {
        format!("{} in filters. ", row.name.as_str())
    };
    let place = format!("Byte {}, {} long.", row.at.get(), row.length);
    format!("{name}{place} A click marks its bytes, a right click copies it as a filter.")
}

/// The menu of `row`: the filters it makes, by its own name and by the one it shares.
fn copies(ui: &mut Ui, row: &PacketRowOwned, fields: &Fields) {
    let own = match fields.filter_of(row, None) {
        Ok(own) => own,
        Err(why) => {
            let off = ui.add_enabled(false, Button::new("Copy as a filter"));
            Tip::new("Copy as a filter").off_because(Some(why)).show(off);
            return;
        }
    };
    let shared = fields.shared(row).and_then(|shared| fields.filter_of(row, Some(shared)).ok());
    for filter in [Some(own), shared].into_iter().flatten() {
        let copy = ui.button(format!("Copy {filter}"));
        let copy = Tip::new("Copy as a filter")
            .text("Copies the filter that passes the packets with this. Paste it into the line above the list.")
            .show(copy);
        if copy.clicked() {
            ui.ctx().copy_text(filter);
            ui.close();
        }
    }
}
