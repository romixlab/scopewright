//! The tree drawn: each level's items in order, an array's elements one at a time or all at once, a trait as a
//! header that folds, and each other item as one row of its kind.

use crate::effects;
use crate::label::{self, Selector};
use crate::question::{self, Guard};
use crate::request::Ask;
use crate::slot::{self, Slots};
use crate::state::{Arrays, Indices, Places, Settings};
use crate::watching::Lives;
use crate::{dedicated, docs, folding, method, property, stream};
use egui::collapsing_header::CollapsingState;
use egui::{Id, Ui};
use sw_tree::Path;
use ve_theme::segments::{Segment, SegmentSize, Segments, picture};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned};

/// What stands beside a part whose definition this app does not know; the line under its level says why.
const CLOSED: &str = "closed: not known to this app";

/// What the drawing of one frame reads and changes.
pub(crate) struct Draw<'a> {
    pub(crate) model: &'a ApiBundleOwned,
    pub(crate) settings: &'a mut Settings,
    pub(crate) places: &'a mut Places,
    pub(crate) lives: &'a Lives,
    pub(crate) asks: &'a mut Vec<Ask>,
    /// Whether calls ask, and the policy.
    pub(crate) guard: &'a Guard,
    /// The id the folds of the view's traits are kept under.
    pub(crate) base: Id,
    /// The slot of the device whose API this is, by its name there: "hub", "ext.cast". `None` for the device's own.
    pub(crate) slot: Option<&'a str>,
    /// The slots of the device; none for the API in a slot.
    pub(crate) slots: &'a mut Slots,
}

/// Draws the items of `level`, reached at `at`.
pub(crate) fn level(draw: &mut Draw<'_>, ui: &mut Ui, level: &ApiLevelOwned, at: &Path) {
    for item in &level.items {
        if !draw.settings.hide_docs {
            docs::above(ui, item, draw.model);
        }
        let path = at.item(item.id.0);
        if let ApiItemKindOwned::Mount { .. } = item.kind {
            slot::mount(draw, ui, item, &path);
        } else if item.is_array() {
            array(draw, ui, item, &path);
        } else {
            one(draw, ui, item, &path, None);
        }
    }
    unknown(draw, ui, level, at);
}

/// Tells the parts of `level` whose definition this app does not know, all in one line that unfolds.
fn unknown(draw: &Draw<'_>, ui: &mut Ui, level: &ApiLevelOwned, at: &Path) {
    let hole = |item: &ApiItemOwned| Some((item.ident.clone(), sw_tree::hole_of(item, draw.model)?.to_string()));
    let holes: Vec<(String, String)> = level.items.iter().filter_map(hole).collect();
    // an empty line would still take the room between two
    if holes.is_empty() {
        return;
    }
    let parts: Vec<(&str, &str)> = holes.iter().map(|(name, why)| (name.as_str(), why.as_str())).collect();
    let called = if *at == Path::root() {
        draw.slot.unwrap_or("This device").to_owned()
    } else {
        label::named(draw, at)
    };
    ui.push_id(folding::id(draw.base, at), |ui| sw_panels::unknown_parts(ui, &called, &parts));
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
    let id = folding::id(draw.base, path);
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
                let keys = ui.muted_label("names the elements of its array by key");
                Tip::new("Keys")
                    .text("The view picks an element by its index; picking one by key is not offered.")
                    .show(keys);
            }
            // Drawn by `slot` and by `trait_item`.
            ApiItemKindOwned::Mount { .. } | ApiItemKindOwned::Trait { .. } => {}
        }
    });
    question::question(draw, ui, path, &label::named(draw, path));
    stream::items(draw, ui, item, path, id);
}

/// The trait `item` at `path`: a header with its label and dedicated views, and its items in the body.
fn trait_item(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, selector: Option<Selector<'_>>, id: Id) {
    let inner = match item.get_as_level(draw.model) {
        Ok(inner) => inner,
        Err(error) => {
            // A level the model cannot give breaks only its own row.
            let hole = sw_tree::hole_of(item, draw.model);
            ui.horizontal_wrapped(|ui| {
                label::label(draw, ui, item, path, selector);
                if let Some(hole) = &hole {
                    Tip::new("Closed").text(hole.to_string()).show(ui.muted_label(CLOSED));
                }
            });
            if hole.is_none() {
                ve_theme::props::notice(ui, Tone::Crit, format!("This trait is not in the API's model: {error}"));
            }
            return;
        }
    };
    let header = CollapsingState::load_with_default_open(ui.ctx(), id, draw.settings.arrays == Arrays::Stack);
    header
        .show_header(ui, |ui| {
            label::label(draw, ui, item, path, selector);
            dedicated::menu(draw, ui, item, inner, path);
            if folding::has_traits(inner) {
                fold_buttons(draw, ui, (&label::named(draw, path), path), None);
            }
        })
        .body(|ui| level(draw, ui, inner, path));
}

/// A button of [fold_buttons].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    /// Expand all.
    Unfold,
    /// Collapse all.
    Fold,
    /// Opens every dedicated view.
    OpenAll,
}

/// Expand all and collapse all of the trait `named` at `path`, unnamed for the whole tree, and everything below it;
/// the header of the view adds the `wand` that opens the dedicated views.
pub(crate) fn fold_buttons(draw: &mut Draw<'_>, ui: &mut Ui, (named, path): (&str, &Path), wand: Option<Segment>) {
    let root = named.is_empty();
    let below = if root {
        "the whole tree".to_owned()
    } else {
        format!("{named} and every trait below it")
    };
    let segment = |picture, name: &str, about: String| {
        let name = if root { name.to_owned() } else { format!("{name} in {named}") };
        let most = folding::FOLDED_MAX;
        Segment::picture(picture, name, format!("{about}; arrays show the elements already read, at most {most} traits"))
    };
    let out = Segments::new(("tree.fold", draw.base, path))
        .size(if root { SegmentSize::Medium } else { SegmentSize::Small })
        .actions([
            (Fold::Unfold, segment(picture::UNFOLD, "Expand all", format!("Unfold {below}"))),
            (Fold::Fold, segment(picture::FOLD, "Collapse all", format!("Fold {below}"))),
        ])
        .actions(wand.map(|wand| (Fold::OpenAll, wand)))
        .show(ui);
    match out.picked {
        Some(Fold::OpenAll) => draw.asks.push(Ask::OpenAll),
        Some(fold) => draw.asks.push(Ask::Fold { at: path.clone(), open: fold == Fold::Unfold }),
        None => {}
    }
}
