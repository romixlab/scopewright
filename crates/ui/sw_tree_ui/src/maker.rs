//! "Make a panel" (DEV-43): the items of the device that the person ticks become a panel file of the project, grouped as the
//! device groups them. Its tile opens with the parts unlocked. A file that exists is never written over.

use crate::state::Places;
use egui::{Button, Context, Role, ScrollArea, TextEdit, Ui, WidgetInfo};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_panel_files::file::WIDGET;
use sw_panel_files::make::{ITEMS_MAX, Wanted, made, path_for};
use sw_panel_files::name::{device_id, labelled};
use sw_panel_files::offer::{Group, Offered, Offers};
use sw_panels::{Api, Failed, MadePanel, Started};
use sw_tree::Path;
use ve_basics::FoldRest;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tone};
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::Count;
use ww_si::units::Item as Entry;

/// The control of the header.
const MAKE: &str = "Make a panel";
/// The button that makes it.
const DONE: &str = "Make the panel";
/// Most height of the list of items, in points; it scrolls past it.
const LIST_HEIGHT_MAX: f32 = 280.0;

/// The device whose items are offered.
#[derive(Clone, Copy)]
pub(crate) struct Device<'a> {
    pub(crate) api: &'a Api,
    pub(crate) role: &'a str,
    /// Its API's crate and version: "portwright_api 0.3.1".
    pub(crate) named: &'a str,
    pub(crate) model: &'a Arc<ApiBundleOwned>,
}

impl Device<'_> {
    /// The crate of its API, as a panel names it.
    fn krate(&self) -> &str {
        self.named.split(' ').next().unwrap_or(self.named)
    }
}

/// The items of an API, with the element of each array that they are of.
struct Listed {
    model: Arc<ApiBundleOwned>,
    elements: Vec<(String, u32)>,
    offers: Arc<Offers>,
}

/// The panel that is being made.
#[derive(Default)]
pub(crate) struct Maker {
    is_open: bool,
    /// Its name; `None` for the usual one.
    name: Option<String>,
    /// The paths of the ticked items.
    ticked: BTreeSet<String>,
    listed: Option<Listed>,
    /// The file on its way, and where it goes.
    sent: Started<()>,
    path: String,
    failed: Option<String>,
    /// The file of the panel made last, empty for none: the groups of the next one are folded as at first.
    made: String,
}

impl Maker {
    /// The control of the header that opens the list of items.
    pub(crate) fn switch(&mut self, ui: &mut Ui) {
        let about = "Choose items of this device for a panel of the project. Its parts are arranged by hand, and its file can be \
                     edited as text.";
        let shown = ui.selectable_label(self.is_open, MAKE);
        if Tip::new(MAKE).text(about).show(shown).clicked() {
            self.is_open = !self.is_open;
        }
    }

    /// The name of the panel and the items to tick, while it is open. Of an array they are of the element that `places` shows.
    pub(crate) fn ui(&mut self, ui: &mut Ui, device: Device<'_>, places: &Places) {
        self.poll(ui.ctx());
        if !self.is_open {
            return;
        }
        ui.push_id("make a panel", |ui| {
            let offers = self.offers(device.model, places);
            self.foot(ui, device, &offers);
            ScrollArea::vertical().max_height(LIST_HEIGHT_MAX).show(ui, |ui| {
                for (at, group) in offers.groups.iter().enumerate() {
                    self.group(ui, group, (device.role, at == 0));
                }
                if offers.is_cut {
                    hint(ui, "The device has more items than are listed here. Any of them can be written in the file.");
                }
            });
            ui.separator();
        });
    }

    fn poll(&mut self, ctx: &Context) {
        for ended in self.sent.poll() {
            match ended {
                Ok(()) => *self = Self { made: core::mem::take(&mut self.path), ..Self::default() },
                Err(why) => {
                    // no tile of it opens, so none is to be unlocked
                    sw_panels::take_made(ctx, &self.path);
                    self.failed = Some(why.to_string());
                }
            }
        }
    }

    fn offers(&mut self, model: &Arc<ApiBundleOwned>, places: &Places) -> Arc<Offers> {
        let element = |array: &str| element_of(places, model, array);
        let is_same =
            |listed: &&Listed| Arc::ptr_eq(&listed.model, model) && listed.elements.iter().all(|(array, at)| element(array) == *at);
        if let Some(listed) = self.listed.as_ref().filter(is_same) {
            return Arc::clone(&listed.offers);
        }
        let elements = RefCell::new(Vec::new());
        let offers = Arc::new(Offers::of(model, &|array| {
            let at = element(array);
            elements.borrow_mut().push((array.to_owned(), at));
            at
        }));
        let (model, elements) = (Arc::clone(model), elements.into_inner());
        self.listed = Some(Listed { model, elements, offers: Arc::clone(&offers) });
        offers
    }

    /// The name, the button that makes the panel, and why the last try failed.
    fn foot(&mut self, ui: &mut Ui, device: Device<'_>, offers: &Offers) {
        let usual = labelled(&device_id(device.krate()));
        let mut name = self.name.clone().unwrap_or(usual);
        let groups = self.wanted(offers);
        let count = Count::<Entry, u32>::new(groups.iter().map(|group| group.items.len() as u32).sum());
        let path = path_for(&name);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Name");
            let field = ui.add(TextEdit::singleline(&mut name).desired_width(180.0)).labelled_by(label.id);
            let about = "The title of the panel. Its file is called after it.";
            if Tip::new("Name").text(about).show(field).changed() {
                self.name = Some(name.clone());
            }
            let off = self.why_not(count, path.is_some());
            let about = format!(
                "Writes {} with {} items and opens it with its parts unlocked. A panel that exists is never written over.",
                path.as_deref().unwrap_or_default(),
                count.get()
            );
            let button = ui.add_enabled(off.is_none(), Button::new(DONE));
            if Tip::new(DONE).text(about).off_because(off).show(button).clicked()
                && let Some(path) = path
            {
                self.make(ui.ctx(), device, (&name, path, &groups));
            }
        });
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, sw_panels::shown(why));
        }
    }

    /// Why no panel can be made of `count` items now.
    fn why_not(&self, count: Count<Entry, u32>, is_named: bool) -> Option<String> {
        if !self.sent.is_empty() {
            return Some("The panel is being made".to_owned());
        }
        if !is_named {
            return Some("The name needs a letter or a digit".to_owned());
        }
        if count.get() == 0 {
            return Some("No item is ticked: tick those the panel shows".to_owned());
        }
        (count.get() > ITEMS_MAX.get()).then(|| {
            format!(
                "{} items are ticked. A panel is made with {} at most; more are added to it afterwards",
                count.get(),
                ITEMS_MAX.get()
            )
        })
    }

    /// The ticked items in their groups, each with the part that fits it best.
    fn wanted(&self, offers: &Offers) -> Vec<Wanted> {
        let of_group = |group: &Group| Wanted {
            path: group.path.clone(),
            items: group
                .items
                .iter()
                .filter(|item| self.ticked.contains(&item.path))
                .filter_map(|item| Some((item.path.clone(), *item.words.as_ref().ok()?.first()?)))
                .collect(),
        };
        offers.groups.iter().map(of_group).collect()
    }

    /// Writes the file of the panel and opens its tile.
    fn make(&mut self, ctx: &Context, device: Device<'_>, (name, path, groups): (&str, String, &[Wanted])) {
        let text = match made(name, device.krate(), groups) {
            Ok(text) => text,
            Err(why) => {
                self.failed = Some(format!("No panel was made: {why}"));
                return;
            }
        };
        let told = MadePanel {
            path: path.clone(),
            device: device_id(device.krate()),
            role: device.role.to_owned(),
        };
        self.failed = None;
        self.path.clone_from(&path);
        let started = self.sent.start(|| sw_panels::spawn(device.api, "panel.make", |api| write(api, path, text)));
        match started {
            Ok(()) => sw_panels::tell_made(ctx, told),
            Err(full) => self.failed = Some(format!("No panel was made: {full}")),
        }
    }

    /// The items of `group`, which `is_open` at first, each to tick.
    fn group(&mut self, ui: &mut Ui, group: &Group, (role, is_open): (&str, bool)) {
        let called = if group.path.is_empty() { role } else { &group.path };
        let usable: Vec<&Offered> = group.items.iter().filter(|item| item.words.is_ok()).collect();
        let count = usable.iter().filter(|item| self.ticked.contains(&item.path)).count();
        let title = format!("{called}: {count} of {} items ticked", group.items.len());
        let salt = (group.array.as_ref().unwrap_or(&group.path), &self.made);
        let mut fold = FoldRest::new(ui, salt).default_open(ui, is_open);
        let header = fold.header(ui, title);
        Tip::new("Group")
            .text("The items as the device groups them. A click shows or folds them.")
            .show(header);
        fold.body(ui, |ui| {
            let mut is_whole = !usable.is_empty() && count == usable.len();
            let off = usable.is_empty().then_some("No part fits any of them");
            let all = ui.add_enabled(off.is_none(), egui::Checkbox::new(&mut is_whole, format!("All of {called}")));
            let about = "Ticks every item of the group that a part fits, or none of them";
            if Tip::new("All").text(about).off_because(off).show(all).changed() {
                let paths = usable.iter().map(|item| item.path.clone());
                if is_whole {
                    self.ticked.extend(paths);
                } else {
                    for path in paths {
                        self.ticked.remove(&path);
                    }
                }
            }
            for item in &group.items {
                self.item(ui, item);
            }
        });
    }

    fn item(&mut self, ui: &mut Ui, item: &Offered) {
        let (word, off) = match &item.words {
            Ok(words) => (words.first(), None),
            Err(why) => (None, Some(why.as_str())),
        };
        let mut is_ticked = word.is_some() && self.ticked.contains(&item.path);
        let shown = ui.add_enabled(off.is_none(), egui::Checkbox::new(&mut is_ticked, &item.name));
        let name = format!("Put {} in the panel", item.path);
        shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, off.is_none(), is_ticked, &name));
        let part = word.map_or_else(String::new, |word| format!("The panel gets a {} of it. {}.", word.text(), word.about()));
        let about = format!("{}\n{part}", item.docs);
        if Tip::new(&item.path).text(about.trim()).off_because(off).show(shown).changed() {
            if is_ticked {
                self.ticked.insert(item.path.clone());
            } else {
                self.ticked.remove(&item.path);
            }
        }
    }
}

/// The element of `array` that the view shows: the one chosen, else the first valid one, else 0.
fn element_of(places: &Places, model: &ApiBundleOwned, array: &str) -> u32 {
    let Ok(path) = Path::parse(array, model) else {
        return 0;
    };
    let chosen = places.get(&path).and_then(|place| place.current);
    chosen.or_else(|| places.indices(&path)?.first().copied()).unwrap_or(0)
}

/// Puts `text` in the project as the new file at `path`, and opens its tile.
async fn write(api: Caller, path: String, text: String) -> Result<(), Failed> {
    let long = |why: String| Failed::new(format!("No panel was made: {why}"));
    let at = DataPathOwned(MaxLen::new(path.clone()).map_err(|why| long(why.to_string()))?);
    sw_panels::put_file(&api, &at, text.as_bytes(), false)
        .await
        .map_err(|why| Failed::new(format!("No panel was made at {path}: {why}. Give it another name")))?;
    let source = WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path: at });
    let kind = MaxLen::new(WIDGET.to_owned()).map_err(|why| long(why.to_string()))?;
    let opened = api.layouts().open_widget(&api.cx(), kind, Some(source), None, None, None).await;
    let unopened = |why: String| Failed::new(format!("The panel is made, its file is {path}. It did not open: {why}"));
    opened.map(drop).map_err(|why| unopened(why.to_string()))
}
