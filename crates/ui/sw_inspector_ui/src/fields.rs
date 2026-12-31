//! The fields of the tracks in the list (TL-383): a row can be dragged onto a lane or an axis, and one of a track with several
//! fields folds them out, a line each.

use egui::{Align2, Response, RichText, Role, Sense, TextStyle, TextWrapMode, Ui, WidgetInfo, WidgetText, pos2, vec2};
use std::collections::{HashMap, HashSet};
use sw_api::sw_api_types::{SessionId, TrackId};
use sw_commands::{Commands, TrackFields};
use sw_panels::Api;
use sw_panels::field::{self, DraggedField, FieldKind, Puts};
use ve_theme::{Tip, Tokens};

/// The fields of the tracks seen so far, which of them are folded out, and the commands their drops and menus sent.
#[derive(Default)]
pub(crate) struct RowFields {
    /// The looks that [Self::known] are of: another one may show other fields.
    looks: u64,
    known: HashMap<TrackId, Vec<DraggedField>>,
    open: HashSet<TrackId>,
    puts: Puts,
}

/// The fields of `track`, called `name`, that a view can show.
fn read(commands: &Commands, track: TrackId, name: &str) -> Vec<DraggedField> {
    match commands.track_fields(track) {
        TrackFields::Items(fields) => fields.iter().map(|info| DraggedField::of_track(track, info, name)).collect(),
        TrackFields::Samples(1) => vec![DraggedField::of_samples(track, name, None)],
        TrackFields::Samples(channels) => (0..channels)
            .map(|channel| DraggedField::of_samples(track, name, Some(channel)))
            .collect(),
        TrackFields::None => Vec::new(),
    }
}

impl RowFields {
    /// Reads the fields of `rows`, a track and its name each, that were not read yet.
    pub(crate) fn read<'r>(&mut self, commands: &Commands, rows: impl Iterator<Item = (TrackId, &'r str)>) {
        let looks = commands.looks_revision();
        if self.looks != looks {
            self.looks = looks;
            self.known.clear();
        }
        for (track, name) in rows {
            self.known.entry(track).or_insert_with(|| read(commands, track, name));
        }
    }

    /// Looks again at the tracks without fields: something was recorded, and one without items has none.
    pub(crate) fn look_again(&mut self) {
        self.known.retain(|_, fields| !fields.is_empty());
    }

    /// The fields of `track`; none before they were read.
    pub(crate) fn of(&self, track: TrackId) -> &[DraggedField] {
        self.known.get(&track).map(Vec::as_slice).unwrap_or_default()
    }

    /// Whether the fields of `track` are folded out; `None` for a track with one field or none.
    pub(crate) fn fold(&self, track: TrackId) -> Option<bool> {
        (self.of(track).len() > 1).then(|| self.open.contains(&track))
    }

    /// How many lines `track` has under its row.
    pub(crate) fn lines(&self, track: TrackId) -> usize {
        if self.fold(track) == Some(true) { self.of(track).len() } else { 0 }
    }

    /// Folds the fields of `track` out, or in again.
    pub(crate) fn turn(&mut self, track: TrackId) {
        if !self.open.remove(&track) {
            self.open.insert(track);
        }
    }

    /// Sends what a menu asked for, and tells what was refused.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, api: &Api, chosen: Option<(DraggedField, field::Put)>) {
        if let Some(chosen) = chosen {
            self.puts.send(ctx, Some(api), chosen);
        }
        self.puts.frame(ctx);
    }
}

/// Lets the person drag the one field of the row `response`, and offers those in `fields` in its menu; what was chosen.
pub(crate) fn on_row(response: &Response, project: SessionId, fields: &[DraggedField]) -> Option<(DraggedField, field::Put)> {
    if let [only] = fields {
        field::pick_up(response, || Some(only.clone()));
    }
    field::menu(response, project, fields)
}

/// Draws the line of `field` under its row, `height` high; what was chosen in its menu, which a click opens too.
pub(crate) fn line(ui: &mut Ui, project: SessionId, field: &DraggedField, height: f32) -> Option<(DraggedField, field::Put)> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, field.name.as_str()));
    let tokens = Tokens::of_ui(ui);
    if response.hovered() {
        ui.painter().rect_filled(rect, tokens.radius.s, tokens.colors.hover);
    }
    let unit = match &field.kind {
        FieldKind::Number(unit) => unit.as_str(),
        FieldKind::Words => "state or text",
        FieldKind::Samples => "samples",
        FieldKind::Column => "column",
    };
    let indent = 3.0 * tokens.space.m;
    let lay = |text: &str, ink, width: f32| {
        let text = WidgetText::from(RichText::new(text).color(ink));
        text.into_galley(ui, Some(TextWrapMode::Truncate), width.max(0.0), TextStyle::Body)
    };
    let kind = lay(unit, tokens.colors.text_muted, rect.width() / 2.0);
    let room = rect.width() - indent - kind.size().x - 2.0 * tokens.space.s;
    let name = lay(&field.name, tokens.colors.text, room);
    let top = |size: egui::Vec2| Align2::LEFT_CENTER.pos_in_rect(&rect).y - size.y / 2.0;
    let (at_name, at_kind) = (
        pos2(rect.left() + indent, top(name.size())),
        pos2(rect.right() - tokens.space.s - kind.size().x, top(kind.size())),
    );
    ui.painter().galley(at_name, name, tokens.colors.text);
    ui.painter().galley(at_kind, kind, tokens.colors.text_muted);
    field::pick_up(&response, || Some(field.clone()));
    let about = "A field of the track. Drag it onto a lane, past the last lane, or onto an axis of an XY view. A click offers the same in a menu.";
    let response = Tip::new(field.name.as_str()).text(about).show(response);
    field::click_menu(&response, project, std::slice::from_ref(field))
}
