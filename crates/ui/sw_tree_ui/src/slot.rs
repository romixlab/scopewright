//! The mount slots of the device (DEV-40): each has a part of the tree of its own, a [TreePanel] on the API loaded in it.
//! It follows its slot itself, so a module that goes, comes back or changes touches nothing else of the view.

use crate::level::{self, Draw};
use crate::panel::TreePanel;
use crate::question::Guard;
use crate::request;
use crate::state::Arrays;
use crate::{docs, folding, label};
use egui::collapsing_header::CollapsingState;
use egui::{Context, Id, Ui};
use sw_panels::Api;
use sw_tree::Path;
use sw_tree::device::Held;
use sw_tree::slots::{DeviceSlots, LEFT_OUT_MAX, SlotLeftOut, SlotPlace};
use ve_basics::calls::im_promise::{Follow, FollowEnd};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemOwned};
use ww_si::Count;
use ww_si::units::Item;

/// Most changes of one slot taken in a frame; the rest come in the next one.
const CHANGES_PER_FRAME_MAX: usize = 32;

/// The slots of the device the view shows.
#[derive(Default)]
pub(crate) struct Slots {
    views: Vec<SlotView>,
    /// Those the session does not reach, each with the reason.
    left_out: Vec<SlotLeftOut>,
    /// How many more it does not reach.
    untold: Count<Item, u64>,
}

/// Where the view stands with a slot.
#[derive(Debug, PartialEq, Eq)]
enum Standing {
    /// The slot did not tell yet.
    Reading,
    /// Nothing is loaded.
    Empty,
    /// The API of the panel is loaded.
    Loaded,
    /// It is not followed, for this reason.
    Unreached(String),
}

/// One slot.
struct SlotView {
    place: SlotPlace,
    follow: Follow<Result<Held, String>>,
    standing: Standing,
    /// The API loaded in the slot now or last.
    panel: TreePanel,
}

impl Slots {
    /// Takes the slots `found` in the API of the device under `role`: one the view has already keeps all it shows.
    pub(crate) fn arrange(&mut self, (api, role): (&Api, &str), guard: &Guard, found: DeviceSlots) {
        let DeviceSlots { places, left_out, untold } = found;
        // a device that did not tell all its slots does not say that one is gone
        if left_out.is_empty() {
            self.views.retain(|view| places.contains(&view.place));
        }
        for view in &mut self.views {
            if matches!(view.standing, Standing::Unreached(_)) {
                view.standing = Standing::Reading;
                view.follow.restart();
            }
        }
        for place in places {
            if !self.views.iter().any(|view| view.place == place) {
                self.views.push(SlotView::new((api, role), guard, place));
            }
        }
        self.left_out = left_out;
        self.untold = untold;
    }

    /// Takes what came for each slot since the last frame; `guard` is the device's, and `watched` how many streams its
    /// own part watches.
    pub(crate) fn update(&mut self, ctx: &Context, guard: &Guard, watched: usize) {
        let all = watched + self.watched();
        for view in &mut self.views {
            view.follow(ctx);
            let others = all.saturating_sub(view.panel.watched());
            view.panel.share(guard, others);
            view.panel.update(ctx);
            view.renew();
        }
    }

    /// How many streams the parts of the slots watch.
    pub(crate) fn watched(&self) -> usize {
        self.views.iter().map(|view| view.panel.watched()).sum()
    }

    /// Opens (`open`) or folds each slot below `at` in the view of `base`, with everything in it.
    pub(crate) fn fold(&self, ctx: &Context, base: Id, at: &Path, open: bool) {
        let above = at.wire();
        for view in self.views.iter().filter(|view| view.place.path.starts_with(&above)) {
            folding::set(ctx, folding::slot(base, &view.place.name), open);
            view.panel.fold(ctx, open);
        }
    }
}

impl SlotView {
    fn new((api, role): (&Api, &str), guard: &Guard, place: SlotPlace) -> Self {
        let entry = format!("{role}.{}", place.name);
        let panel = TreePanel::of_slot(api.clone(), (entry.clone(), place.name.clone()), guard);
        let caller = sw_panels::caller(api);
        let open = move || request::slot(caller.clone(), entry.clone());
        Self {
            place,
            follow: Follow::spawn(api.runtime(), "tree.slot", open),
            standing: Standing::Reading,
            panel,
        }
    }

    /// Asks the slot anew what is loaded when a request of its panel found another API there.
    fn renew(&mut self) {
        if self.panel.takes_renewal() {
            self.standing = Standing::Reading;
            self.follow.restart();
        }
    }

    /// Takes the changes of the slot.
    fn follow(&mut self, ctx: &Context) {
        for held in self.follow.take(CHANGES_PER_FRAME_MAX) {
            self.standing = match held {
                Ok(Held::Loaded { loaded, model }) => {
                    self.panel.load(loaded, model);
                    Standing::Loaded
                }
                Ok(Held::Empty) => {
                    self.panel.unload();
                    Standing::Empty
                }
                Err(why) => {
                    self.panel.unload();
                    Standing::Unreached(why)
                }
            };
        }
        if self.follow.has_items() {
            ctx.request_repaint();
        } else if self.follow.gap().is_some() {
            // changes were missed: it is asked anew what is there
            self.follow.restart();
        } else if let Some(end) = self.follow.ended()
            && !matches!(self.standing, Standing::Unreached(_))
        {
            self.panel.unload();
            self.standing = Standing::Unreached(match end {
                FollowEnd::Ended | FollowEnd::Lost => "the session stopped following it".to_owned(),
                FollowEnd::Full(full) => full.to_string(),
            });
        }
    }

    /// Whether it is the slot `item` at the path `at`, or one of the array it is.
    fn is_at(&self, item: &ApiItemOwned, at: &[u32]) -> bool {
        let path = &self.place.path;
        path.starts_with(at) && path.len() == at.len() + usize::from(item.is_array())
    }

    /// Its row, and below it the tree of the API loaded in it: once that is gone, the last one with its controls off.
    fn draw(&mut self, draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
        match self.panel.model() {
            Some(model) => self.tree(draw, ui, (item, path), &model),
            None => {
                ui.horizontal_wrapped(|ui| self.title(draw, ui, item, path));
            }
        }
        if let Some(why) = self.panel.ended() {
            ve_theme::props::notice(ui, Tone::Warn, why);
        }
    }

    fn tree(&mut self, draw: &mut Draw<'_>, ui: &mut Ui, (item, path): (&ApiItemOwned, &Path), model: &ApiBundleOwned) {
        let id = folding::slot(draw.base, &self.place.name);
        let header = CollapsingState::load_with_default_open(ui.ctx(), id, draw.settings.arrays == Arrays::Stack);
        let name = self.place.name.clone();
        header
            .show_header(ui, |ui| {
                self.title(draw, ui, item, path);
                if folding::has_traits(&model.root) {
                    self.panel.paint(ui, model, draw.settings, |draw, ui| {
                        level::fold_buttons(draw, ui, (&name, &Path::root()), None);
                    });
                }
            })
            .body(|ui| {
                if !draw.settings.hide_docs {
                    docs::draw(ui, &model.root.docs);
                }
                self.panel
                    .paint(ui, model, draw.settings, |draw, ui| level::level(draw, ui, &model.root, &Path::root()));
            });
    }

    /// Its label, its name in an array of slots, and what it holds.
    fn title(&self, draw: &Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
        label::label(draw, ui, item, path, None);
        if item.is_array() {
            let name = self.place.name.rsplit('.').next().unwrap_or_default();
            Tip::new("Slot").text("The name the device gives this slot").show(ui.label(name));
        }
        let gone = self.panel.loaded().filter(|_| self.standing != Standing::Loaded);
        if let Some(gone) = gone {
            let warn = ui.tokens().colors.warn;
            Tip::new("Gone")
                .text("It is no longer in this slot. Its tree stays as it was, with its controls off, until another one comes")
                .show(ui.colored_label(warn, format!("{gone} is gone")));
        }
        match &self.standing {
            Standing::Reading => {
                ui.muted_label("reading what is loaded");
            }
            Standing::Empty => {
                Tip::new("Empty")
                    .text("Nothing is loaded in this slot. What the device loads there shows here by itself")
                    .show(ui.muted_label("empty"));
            }
            Standing::Loaded => self.loaded(ui),
            Standing::Unreached(why) => {
                let crit = ui.tokens().colors.crit;
                Tip::new("Not reached").text(why.as_str()).show(ui.colored_label(crit, "not reached"));
            }
        }
    }

    /// The API loaded now.
    fn loaded(&self, ui: &mut Ui) {
        let Some(loaded) = self.panel.loaded() else { return };
        Tip::new("Loaded")
            .text("The crate and version of the API the device loaded in this slot, as the device tells")
            .show(ui.label(loaded.to_string()));
        if self.panel.model().is_none() {
            let crit = ui.tokens().colors.crit;
            Tip::new("No introspection")
                .text("The device does not tell what this API has, so nothing of it can be shown")
                .show(ui.colored_label(crit, "answers no introspection"));
        }
    }
}

/// Draws the slot `item` at `path`, or each slot of the array it is.
pub(crate) fn mount(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
    // each part draws with the settings of this one, so its slots are taken out while they are drawn
    let mut slots = std::mem::take(draw.slots);
    let at = path.wire();
    let mut is_shown = false;
    for view in slots.views.iter_mut().filter(|view| view.is_at(item, &at)) {
        is_shown = true;
        let name = view.place.name.clone();
        ui.push_id(name, |ui| view.draw(draw, ui, item, path));
    }
    if !is_shown {
        let (text, why) = if draw.slot.is_some() {
            ("not reached", "It is inside a loaded module; only the slots of the device itself are reached")
        } else if slots.left_out.is_empty() {
            ("no slots", "The device has no slot of this array now; connect it again after it gained one")
        } else {
            ("not reached", "The line of the slots not reached, above the tree, says why")
        };
        ui.horizontal_wrapped(|ui| {
            label::label(draw, ui, item, path, None);
            Tip::new("Slot").text(why).show(ui.muted_label(text));
        });
    }
    *draw.slots = slots;
}

/// Names the slots of the device that are not reached, each with the reason, in one line that unfolds.
pub(crate) fn left_out(draw: &Draw<'_>, ui: &mut Ui) {
    let Slots { left_out, untold, .. } = &*draw.slots;
    if left_out.is_empty() {
        return;
    }
    let count = u64::try_from(left_out.len()).unwrap_or(u64::MAX).saturating_add(untold.get());
    ve_basics::fold_rest(ui, draw.base.with("slots left out"), format!("Slots not reached: {count}"), |ui| {
        for SlotLeftOut { name, why } in left_out {
            ui.label(format!("{name}: {why}"));
        }
        if untold.get() > 0 {
            ui.label(format!("{} more; the first {LEFT_OUT_MAX} are named", untold.get()));
        }
    });
}
