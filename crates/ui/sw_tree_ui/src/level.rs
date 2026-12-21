//! The tree drawn: each level's items in order, an array's elements one at a time or all at once, a trait as a
//! header that folds, and each other item as one row of its kind.

use crate::effects;
use crate::label::{self, Selector};
use crate::question::{self, Guard};
use crate::request::Ask;
use crate::state::{Arrays, Indices, Places, Settings};
use crate::watching::Lives;
use crate::{dedicated, method, property, stream};
use egui::collapsing_header::CollapsingState;
use egui::{Id, Ui};
use sw_tree::Path;
use ve_theme::{Tone, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned};

/// What the drawing of one frame reads and changes.
pub(crate) struct Draw<'a> {
    pub(crate) model: &'a ApiBundleOwned,
    pub(crate) settings: &'a mut Settings,
    pub(crate) places: &'a mut Places,
    pub(crate) lives: &'a Lives,
    pub(crate) asks: &'a mut Vec<Ask>,
    /// Whether calls ask, and the policy.
    pub(crate) guard: &'a Guard,
    /// Opens (`true`) or folds (`false`) every trait in this frame, as the arrays' mode changes.
    pub(crate) set_open: Option<bool>,
}

/// Draws the items of `level`, reached at `at`.
pub(crate) fn level(draw: &mut Draw<'_>, ui: &mut Ui, level: &ApiLevelOwned, at: &Path) {
    for item in &level.items {
        let path = at.item(item.id.0);
        if item.is_array() {
            array(draw, ui, item, &path);
        } else {
            one(draw, ui, item, &path, None);
        }
    }
}

/// The elements of the array `item` at `path` the mode shows: the one chosen, or every valid one.
fn array(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
    let place = draw.places.entry(path);
    if place.indices.is_none() {
        place.indices = Some(Indices::Asked);
        draw.asks.push(Ask::Indices(path.clone()));
    }
    let current = place.current;
    let valid = draw.places.indices(path).map(<[u32]>::to_vec);
    // Before the indices are read, element 0 shows, marked as not valid.
    let first = valid.as_ref().and_then(|valid| valid.first().copied()).unwrap_or(0);
    let shown = match draw.settings.arrays {
        Arrays::Unroll => valid.clone().unwrap_or_else(|| vec![first]),
        Arrays::Stack => vec![current.unwrap_or(first)],
    };
    for index in shown {
        let mut chosen = index;
        let selector = Selector { chosen: &mut chosen, valid: valid.as_deref() };
        ui.push_id(index, |ui| one(draw, ui, item, &path.index(index), Some(selector)));
        if chosen != index {
            draw.places.entry(path).current = Some(chosen);
        }
    }
}

/// The item `item` at `path`, an array's element with its `selector`.
fn one(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, selector: Option<Selector<'_>>) {
    let id = ui.make_persistent_id(("device-api", path));
    if let ApiItemKindOwned::Trait { .. } = item.kind {
        trait_item(draw, ui, item, path, selector, id);
        return;
    }
    // The row wraps at the view's width: a row wider than the view would scroll the whole tree sideways.
    ui.horizontal_wrapped(|ui| {
        label::label(draw, ui, item, path, selector);
        effects::badges(ui, item);
        match &item.kind {
            ApiItemKindOwned::Method { args, return_ty, .. } => {
                method::method(draw, ui, item, path, args, return_ty.as_ref(), id);
            }
            ApiItemKindOwned::Property { ty, access, .. } => property::property(draw, ui, item, path, ty, *access, id),
            ApiItemKindOwned::Stream { is_up: true, .. } => stream::watch(draw, ui, item, path, None, id),
            ApiItemKindOwned::StreamFn { args, return_ty, .. } => {
                stream::watch(draw, ui, item, path, Some((args, return_ty.as_ref())), id);
            }
            ApiItemKindOwned::Stream { ty, is_up: false } | ApiItemKindOwned::FlowSink { ty, .. } => {
                stream::sink(draw, ui, item, path, ty, id);
            }
            ApiItemKindOwned::Keys { .. } => {
                ui.muted_label("names the elements of its array by key")
                    .on_hover_text("The view picks an element by its index; picking one by key is not offered.");
            }
            ApiItemKindOwned::Mount { .. } => {
                ui.muted_label("a slot for another API")
                    .on_hover_text("What it holds has an API of its own, read at run time: open that device's view to reach it.");
            }
            ApiItemKindOwned::Trait { .. } => {}
        }
    });
    question::question(draw, ui, path, &label::named(path, draw.model));
    stream::items(draw, ui, item, path, id);
}

/// The trait `item` at `path`: a header with its label and dedicated views, and its items in the body.
fn trait_item(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, selector: Option<Selector<'_>>, id: Id) {
    let inner = match item.get_as_level(draw.model) {
        Ok(inner) => inner,
        Err(error) => {
            // A level the model cannot give breaks only its own row.
            label::label(draw, ui, item, path, selector);
            ve_theme::props::notice(ui, Tone::Crit, format!("This trait is not in the API's model: {error}"));
            return;
        }
    };
    let mut header = CollapsingState::load_with_default_open(ui.ctx(), id, draw.settings.arrays == Arrays::Stack);
    if let Some(open) = draw.set_open {
        header.set_open(open);
    }
    header
        .show_header(ui, |ui| {
            label::label(draw, ui, item, path, selector);
            dedicated::menu(draw, ui, item, inner, path);
        })
        .body(|ui| level(draw, ui, inner, path));
}
