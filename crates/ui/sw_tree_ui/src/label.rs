//! An item's label: its kind in colour and its name, with its id, path, version and docs on hover; an array's
//! brackets around the index of the element shown, with the selector of another.

use crate::draw::Draw;
use crate::state::Arrays;
use egui::text::LayoutJob;
use egui::{Color32, Label, Response, Role, ScrollArea, Sense, TextFormat, TextStyle, Ui, WidgetInfo};
use sw_tree::{Path, Toward, adjacent};
use ve_theme::segments::{Segment, SegmentLook, SegmentSize, SegmentValue, Segments, picture};
use ve_theme::{Tip, Tokens, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, Multiplicity, PropertyAccess, TypeOwned};

/// Most height of the list of an array's indices to jump to, in points; it scrolls past it.
const JUMP_HEIGHT_MAX: f32 = 240.0;

/// The index of the element of an array a row shows, which the person may change.
pub(crate) struct Selector<'s> {
    pub(crate) chosen: &'s mut u32,
    /// The array's valid indices, ascending, once read.
    pub(crate) valid: Option<&'s [u32]>,
}

/// `path` by name, as controls are named for screen readers and tests: "bank[0].threshold"; in a slot of the device with
/// the slot's name before it, "hub.threshold".
pub(crate) fn named(draw: &Draw<'_>, path: &Path) -> String {
    let named = path.named(draw.model).unwrap_or_else(|_not_in_model| path.to_string());
    match draw.slot {
        Some(slot) => format!("{slot}.{named}"),
        None => named,
    }
}

/// Names the control `response`, a `kind`, `name` for screen readers and tests: `"Call set_mode"`.
pub(crate) fn name(response: &Response, kind: Role, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// The kind of `item` as its label writes it, its colour and what it is.
fn kind_of(item: &ApiItemOwned, tokens: &Tokens) -> (&'static str, Color32, &'static str) {
    let [method, property, stream, sink, traits] = tokens.colors.cat;
    match item.kind {
        ApiItemKindOwned::Method { .. } => ("fn", method, "A method: fill in its arguments and call it."),
        ApiItemKindOwned::Property { .. } => ("property", property, "A property: read it, and write it when it may be."),
        ApiItemKindOwned::Stream { is_up: true, .. } => ("stream", stream, "A stream from the device: watch its items."),
        ApiItemKindOwned::StreamFn { .. } => ("stream fn", stream, "A stream opened by a call: fill in its arguments and watch its items."),
        ApiItemKindOwned::Stream { is_up: false, .. } | ApiItemKindOwned::FlowSink { .. } => {
            ("sink", sink, "A sink to the device: send it an item.")
        }
        ApiItemKindOwned::Trait { .. } => ("trait", traits, "A group of items: unfold it to see them."),
        ApiItemKindOwned::Keys { .. } => ("keys", tokens.colors.text_muted, "The keys of the elements of an array."),
        ApiItemKindOwned::Mount { .. } => ("mount", tokens.colors.text_muted, "A slot where another API is mounted."),
    }
}

/// Whether a recording has a track for an item of this kind: a stream from the device, and a property a host observes.
fn is_recorded(kind: &ApiItemKindOwned) -> bool {
    match kind {
        ApiItemKindOwned::Stream { is_up, .. } => *is_up,
        ApiItemKindOwned::Property { access, .. } => {
            matches!(access, PropertyAccess::ReadOnly { observe: true } | PropertyAccess::ReadWrite { observe: true })
        }
        _ => false,
    }
}

/// Whether a panel can show, set or call an item of this kind.
fn is_for_panels(kind: &ApiItemKindOwned) -> bool {
    matches!(
        kind,
        ApiItemKindOwned::Method { .. } | ApiItemKindOwned::Property { .. } | ApiItemKindOwned::Stream { is_up: true, .. }
    )
}

/// How an item is dragged, as its tooltip tells; a recorded one also goes on the timeline.
fn drag_told(is_recorded: bool) -> &'static str {
    if is_recorded {
        "Once recorded, drag it onto a lane, past the last lane, or onto an axis of an XY view. A click offers the same in a \
         menu. Recorded or not, a panel of the project takes it while its parts are unlocked."
    } else {
        "Drag it onto a panel of the project whose parts are unlocked to add it there."
    }
}

/// What the tooltip tells of `item` at `path` beside its kind: where it is, since when, and its docs.
fn told(draw: &Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
    let tokens = ui.tokens();
    ui.label(format!("Resource id: {}", item.id.0));
    ui.label(format!("Full path: {path}"));
    if let Ok(named) = path.named(draw.model) {
        ui.label(format!("By name: {named}"));
    }
    if let Some(since) = item.since {
        let version = format!("Since wire version {since}");
        ui.colored_label(tokens.colors.warn, version);
    }
    if !item.docs.is_empty() {
        ui.separator();
    }
    for doc in &item.docs {
        ui.colored_label(tokens.colors.good, doc);
    }
}

/// The label of `item` at `path`; for an array's element, its brackets and `selector`.
pub(crate) fn label(draw: &Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, selector: Option<Selector<'_>>) {
    let tokens = ui.tokens();
    let (kind, color, about) = kind_of(item, &tokens);
    let mut job = LayoutJob::default();
    let mono = TextStyle::Monospace.resolve(ui.style());
    job.append(kind, 0.0, TextFormat { font_id: mono, color, ..TextFormat::default() });
    let body = TextStyle::Body.resolve(ui.style());
    job.append(
        &item.ident,
        tokens.space.s,
        TextFormat {
            font_id: body,
            color: tokens.colors.text,
            ..TextFormat::default()
        },
    );
    let carried = draw.fields.filter(|_| is_for_panels(&item.kind));
    let has_track = is_recorded(&item.kind);
    let sense = match carried {
        Some(_) if has_track => Sense::click_and_drag(),
        Some(_) => Sense::drag(),
        None => Sense::hover(),
    };
    let shown = ui.add(Label::new(job).selectable(false).sense(sense)).on_hover_ui(|ui| {
        ui.label(about);
        if carried.is_some() {
            ui.label(drag_told(has_track));
        }
        told(draw, ui, item, path);
    });
    if let Some((fields, role)) = carried
        && let Ok(name) = path.named(draw.model)
    {
        let of = (role, name.as_str());
        if has_track {
            fields.label(&shown, of);
        } else {
            fields.plain_label(&shown, of);
        }
    }
    brackets(draw, ui, item, path, selector);
}

/// The brackets of an array's element, with its `selector`; nothing for an item that is no array.
fn brackets(draw: &Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, selector: Option<Selector<'_>>) {
    let Multiplicity::Array { index_type_idx } = item.multiplicity else {
        return;
    };
    let tokens = ui.tokens();
    Tip::new("Array")
        .text("The index of the element shown is inside the brackets")
        .show(ui.colored_label(tokens.colors.text_muted, "["));
    if let Some(type_idx) = index_type_idx {
        ui.label("Custom index").on_hover_ui(|ui| {
            match draw.model.get_ty(type_idx.0) {
                Ok((ty, _)) => match ty.human_definition(draw.model, false) {
                    Ok(definition) => ui.monospace(format!("The array is indexed by this type:\n{definition}")),
                    Err(error) => ui.label(format!("The index type cannot be written: {error}")),
                },
                Err(error) => ui.label(format!("The index type is not in the model: {error}")),
            };
        });
    }
    if let Some(selector) = selector {
        index_selector(draw, ui, path, selector);
    }
    ui.colored_label(tokens.colors.text_muted, "]");
}

/// `<` index `>` to pick an element while arrays stack, with a list of the valid ones on a right click; the index
/// alone when they unroll. An index that is not valid shows red.
fn index_selector(draw: &Draw<'_>, ui: &mut Ui, element: &Path, selector: Selector<'_>) {
    let Selector { chosen, valid } = selector;
    let stack = draw.settings.arrays == Arrays::Stack;
    let invalid = !valid.is_some_and(|valid| valid.contains(chosen));
    let crit = ui.tokens().colors.crit;
    if !stack {
        let text = egui::RichText::new(chosen.to_string());
        let shown = ui.label(if invalid { text.color(crit) } else { text });
        let about = if invalid {
            "Index is invalid: the array has no element of it"
        } else {
            "Which element of the array this is"
        };
        Tip::new("Index").text(about).show(shown);
        return;
    }
    let array = element.parent().map_or_else(String::new, |array| named(draw, &array));
    let mut look = SegmentLook::of_ui(ui);
    if invalid {
        look.ink = crit;
    }
    let steps = |toward| valid.and_then(|valid| adjacent(*chosen, valid, toward));
    let (lower, higher) = (steps(Toward::Lower), steps(Toward::Higher));
    let out = stepper((*chosen, &array), invalid, (lower, higher)).look(look).show(ui);
    if let Some(index) = out.segment(&Step::Index) {
        index.context_menu(|ui| jump(draw, ui, element, chosen, valid));
    }
    let next = match out.picked {
        Some(Step::Lower) => lower,
        Some(Step::Higher) => higher,
        Some(Step::Index) | None => None,
    };
    if let Some(index) = next {
        *chosen = index;
    } else if let Some((_, entered)) = out.value {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the segment keeps it whole and within u32"
        )]
        let index = entered as u32;
        *chosen = index;
    }
}

/// A segment of the index selector.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// To the next lower valid index.
    Lower,
    /// The index.
    Index,
    /// To the next higher valid index.
    Higher,
}

/// The index `chosen` of `array`, between the buttons to the next valid indices, `lower` and `higher`.
fn stepper((chosen, array): (u32, &str), invalid: bool, (lower, higher): (Option<u32>, Option<u32>)) -> Segments<Step> {
    let about = if invalid {
        "Index is invalid: the array has no element of it. Right-click lists the valid ones."
    } else {
        "The element shown: drag or type another index. Right-click lists the valid ones."
    };
    let index = Segment::text("", about).named(format!("Index of {array}"));
    let back = Segment::picture(picture::PREVIOUS, format!("Previous of {array}"), "The next lower valid index");
    let on = Segment::picture(picture::NEXT, format!("Next of {array}"), "The next higher valid index");
    let none = |to: Option<u32>, end| to.is_none().then_some(end);
    Segments::new(("tree.index", array))
        .size(SegmentSize::Small)
        .actions([(Step::Lower, back.off_because(none(lower, "No valid index below this one")))])
        .value(Step::Index, index, SegmentValue::whole(f64::from(chosen), 0.0..=f64::from(u32::MAX), ""))
        .actions([(Step::Higher, on.off_because(none(higher, "No valid index above this one")))])
}

/// The list of the valid indices to jump to, each marked when a place inside its element was used.
fn jump(draw: &Draw<'_>, ui: &mut Ui, element: &Path, chosen: &mut u32, valid: Option<&[u32]>) {
    let (Some(valid), Some(array)) = (valid, element.parent()) else {
        ui.label("The array's valid indices are not read yet.");
        return;
    };
    ui.label("Jump to index:");
    ScrollArea::vertical().max_height(JUMP_HEIGHT_MAX).show(ui, |ui| {
        for &index in valid {
            if index == *chosen {
                Tip::new("Current").text("The element shown now").show(ui.label(format!("{index} (current)")));
                continue;
            }
            let used = if draw.places.is_child_used(&array.index(index)) {
                " (used)"
            } else {
                ""
            };
            let about = "Show this element; (used) marks one where a call, a read, a write or a watch happened";
            let element = ui.button(format!("{index}{used}"));
            if Tip::new(format!("Element {index}")).text(about).show(element).clicked() {
                *chosen = index;
                ui.close();
            }
        }
    });
}

/// The name of type `ty`, with its definition on hover.
pub(crate) fn type_label(ui: &mut Ui, ty: &TypeOwned, model: &ApiBundleOwned) {
    let name = ty.human_name(false, model).unwrap_or_else(|error| format!("<{error}>"));
    ui.label(name).on_hover_ui(|ui| {
        match ty.human_definition(model, false) {
            Ok(definition) => ui.monospace(definition),
            Err(error) => ui.label(format!("Its definition is not in the model: {error}")),
        };
    });
}
