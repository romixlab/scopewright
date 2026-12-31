//! Dedicated views: a trait that a `_ui` crate shows on its own (`sw_panels::views_of`) gets a menu beside its
//! header that opens one on this place, or on every element of its array; "open all" opens one for every place
//! of such a trait in the API. Each opens through `layouts.open_widget`, so an agent may do the same.

use crate::draw::Draw;
use crate::label;
use crate::request::{Ask, Opening};
use crate::state::{Indices, Places};
use egui::{Button, Popup, RichText, Role, Ui};
use sw_panels::views_of;
use sw_tree::walk::trait_of;
use sw_tree::{Path, TraitRef, walk};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemOwned, ApiLevelOwned};

/// Whether a `_ui` crate shows trait `name` on its own.
fn is_known(name: &TraitRef) -> bool {
    views_of(&name.krate, &name.name).next().is_some()
}

/// Whether any trait of the API of `model` has a dedicated view.
pub(crate) fn any_known(model: &ApiBundleOwned) -> bool {
    let traits = u32::try_from(model.traits.len()).unwrap_or(u32::MAX);
    (0..traits)
        .filter_map(|at| model.get_trait(at).ok())
        .any(|level| trait_of(level, model).is_ok_and(|t| is_known(&t)))
}

/// The views of the trait at each of `paths`, by name in `model`.
fn openings<'p>(model: &ApiBundleOwned, name: &TraitRef, paths: impl Iterator<Item = Path> + 'p) -> Vec<Opening> {
    let named: Vec<String> = paths.filter_map(|path| path.named(model).ok()).collect();
    views_of(&name.krate, &name.name)
        .flat_map(|kind| named.iter().map(|path| Opening { kind: kind.kind, path: path.clone() }))
        .collect()
}

/// The menu of the dedicated views of the trait `level` of `item` at `path`; nothing for a trait without one.
pub(crate) fn menu(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, level: &ApiLevelOwned, path: &Path) {
    let Ok(name) = trait_of(level, draw.model) else { return };
    if !is_known(&name) {
        return;
    }
    let accent = ui.tokens().colors.accent;
    let why = draw
        .slot
        .map(|_| "A dedicated view opens on a device itself, not on what is loaded in a slot of it");
    let button = ui.add_enabled(why.is_none(), Button::new(RichText::new(ph::MAGIC_WAND).color(accent)));
    let button = Tip::new("Dedicated views")
        .text(format!("{} has a dedicated view: open it in a tab of its own", name.name))
        .off_because(why)
        .show(button);
    label::name(&button, Role::Button, &format!("Dedicated views of {}", label::named(draw, path)));
    let array = path.parent().filter(|_| item.is_array() && path.is_element());
    let valid = array.as_ref().and_then(|array| draw.places.indices(array)).map(<[u32]>::to_vec);
    Popup::menu(&button).show(|ui| {
        let one = Tip::new("Open dedicated view")
            .text("Opens the view of this place")
            .show(ui.button("Open dedicated view"));
        if one.clicked() {
            draw.asks.push(Ask::Views(openings(draw.model, &name, std::iter::once(path.clone()))));
        }
        let Some(array) = &array else { return };
        let all = ui.add_enabled(valid.is_some(), Button::new("Open dedicated view for all items"));
        let unread = valid.is_none().then_some("The array's valid indices are not read yet");
        let all = Tip::new("Open dedicated view for all items")
            .text("Opens a view of each valid element of the array")
            .off_because(unread)
            .show(all);
        if all.clicked()
            && let Some(valid) = &valid
        {
            let elements = valid.iter().map(|&index| array.index(index));
            draw.asks.push(Ask::Views(openings(draw.model, &name, elements)));
        }
    });
}

/// The button that opens a terminal on the serial port `level` of `item` at `path`; nothing for another trait.
pub(crate) fn terminal(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, level: &ApiLevelOwned, path: &Path) {
    let is_port = trait_of(level, draw.model).is_ok_and(|name| sw_terminal_ask::is_serial_port(&name.krate, &name.name));
    if !is_port || (item.is_array() && !path.is_element()) {
        return;
    }
    let in_slot = draw
        .slot
        .map(|_| "A terminal opens on a port of the device itself, not on what is loaded in a slot of it");
    let port = path.named(draw.model).ok();
    let nameless = port.is_none().then_some("The API gives this port no name to open it by");
    let help = "Opens a terminal on this port: what you type goes to it, with the line settings used last";
    let button = ActionButton::new("Open terminal", help).disabled_because(sw_terminal_ask::why_no_terminal().or(in_slot).or(nameless));
    let button = ui.add(button);
    label::name(&button, Role::Button, &format!("Open terminal of {}", label::named(draw, path)));
    if let (true, Some(port)) = (button.clicked(), port) {
        draw.asks.push(Ask::Terminal(port));
    }
}

/// How far "open all" got.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Walked {
    /// Arrays on the way are being read; the walk goes on once they are.
    Reading,
    /// Every place of a known trait, with its views.
    Open(Vec<Opening>),
    /// The walk cannot go on.
    Failed(String),
}

/// Walks the API of `model` for "open all": asks for the indices of each array on the way not read yet.
pub(crate) fn walk_on(model: &ApiBundleOwned, places: &mut Places, asks: &mut Vec<Ask>) -> Walked {
    let found = match walk(model, &is_known, &|path| places.indices(path)) {
        Ok(found) => found,
        Err(error) => return Walked::Failed(format!("Opening every view failed: {error}")),
    };
    if found.unread.is_empty() {
        let views = found.open.iter().flat_map(|(path, name)| openings(model, name, std::iter::once(path.clone())));
        return Walked::Open(views.collect());
    }
    for array in found.unread {
        let place = places.entry(&array);
        match &place.indices {
            None => {
                place.indices = Some(Indices::Asked);
                asks.push(Ask::Indices(array));
            }
            Some(Indices::Failed(why)) => return Walked::Failed(format!("Reading an array on the way failed: {why}")),
            Some(Indices::Asked | Indices::Known(_)) => {}
        }
    }
    Walked::Reading
}
