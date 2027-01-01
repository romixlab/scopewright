//! A step on tables of the project in a tile (DATA-17): the steps there are, then the view of the one chosen, and a name
//! under which its result is kept.
//!
//! The layout keeps the tables and never the step: a step of a program starts by a person's click alone, not with the app.

use super::opened::Entries;
use super::tables::TABLES_MAX;
use super::{StepMade, StepView, StepWish, columns, keep};
use crate::entry_tile::{self, EntryTile};
use egui::{Id, ScrollArea, Ui, WidgetText};
use eventfull_step_api::StepInfoOwned;
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_data_ui::{Followed, InFront};
use sw_modules::StepModule;
use sw_panels::{Api, WidgetKind};
use sw_plot_ui::Reader;
use sw_recipe_ui::{RecipeWork, StepName, TableMenu, Target, TargetWords, add_table, kept_at, module_ui};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tone, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const STEP: &str = "data-step";
/// The tab's title while the tile has no entry.
const TITLE: &str = "Step";
/// How often the list of steps is made again while it shows, in seconds: the person may allow a program meanwhile.
const LIST_AGAIN: f64 = 1.0;
/// How many names with a number after them are tried for a result.
const NAMES_MAX: u32 = 1000;
/// What the row of the result's name says.
const KEEP_AS: TargetWords = TargetWords {
    label: "Keep as",
    help: "The name of the result in the project. A / makes a folder: fits/sample 1",
    replace: "Replace",
};

inventory::submit!(WidgetKind {
    kind: STEP,
    about: "A step on tables of the project, such as a fit or a filter, with its settings and its result in one plot",
    traits: &[],
    spawn: |_source| Box::new(StepWidget::default()),
});

/// Tells the modules of steps in use now.
type Modules = Box<dyn Fn() -> Vec<StepModule> + Send>;

/// Tells the session in front in a window.
type Session = Box<dyn Fn() -> SessionId + Send>;

/// A step on tables of the project in front.
pub struct StepPanel {
    entries: Entries,
    /// The tables of the project, to add one.
    menu: TableMenu,
    /// The step chosen, on the tables of `entries`.
    view: Option<Box<StepView>>,
    reader: Reader,
    modules: Modules,
    /// The modules in the list, and when they were asked.
    listed: Option<(f64, Vec<StepModule>)>,
    target: Target,
    /// The table and the step that `target` is named after.
    named: Option<(DataPathOwned, String)>,
    keeping: RecipeWork,
    /// The step chosen before the tile opened, until its tables are there.
    chosen: Option<StepName>,
    /// Why that step could not open.
    unopened: Option<String>,
    /// Where the last result was kept, or why it was not.
    told: Option<Result<DataPathOwned, String>>,
    /// A result kept that nobody took yet.
    kept: Option<DataPathOwned>,
}

impl StepPanel {
    /// Steps out of `modules` on the tables at `paths` of the project that `in_front` tells. They are followed and results are
    /// kept through `api`, and read through `reader`.
    pub fn new(
        api: Api,
        reader: Reader,
        in_front: InFront,
        modules: impl Fn() -> Vec<StepModule> + Send + 'static,
        paths: Vec<DataPathOwned>,
    ) -> Self {
        Self {
            keeping: RecipeWork::new(api.clone()),
            chosen: None,
            unopened: None,
            menu: TableMenu::new(api.clone()),
            entries: Entries::new(api, reader.clone(), in_front, paths),
            view: None,
            reader,
            modules: Box::new(modules),
            listed: None,
            target: Target::default(),
            named: None,
            told: None,
            kept: None,
        }
    }

    /// The same tile, which opens with `step` in the place of the list. Only a person's click chooses one: a program starts
    /// with it.
    #[must_use]
    pub fn with_step(self, step: StepName) -> Self {
        Self { chosen: Some(step), ..self }
    }

    /// Where a result was kept since the last call.
    pub fn take_kept(&mut self) -> Option<DataPathOwned> {
        self.kept.take()
    }

    /// Where the tables of the tile lie, the first one first.
    pub fn paths(&self) -> impl Iterator<Item = &DataPathOwned> {
        self.entries.paths()
    }

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.menu.poll(ui.ctx());
        self.entries.poll(ui.ctx(), &mut self.view);
        self.open_chosen();
        self.keep_went_on(ui.ctx());
        self.entries.failed_ui(ui);
        if self.view.is_some() {
            self.view_ui(ui);
            return;
        }
        self.entries.left();
        let is_open = self.entries.tables().is_some();
        if !is_open && self.entries.count().get() == 1 {
            self.entries.alone_ui(ui);
            return;
        }
        self.told_ui(ui);
        if let Some(why) = &self.unopened {
            notice(ui, Tone::Warn, why.as_str());
        }
        self.entries.ui(ui);
        self.add_ui(ui);
        ui.separator();
        self.list_ui(ui);
    }

    /// The menu that adds a table before a step is chosen.
    fn add_ui(&mut self, ui: &mut Ui) {
        let off = self.entries.off_to_add();
        let paths: Vec<DataPathOwned> = self.entries.paths().cloned().collect();
        let help = "Opens the tables of the project. A step that takes several gets the one chosen too.";
        let chosen = add_table(ui, "Add a table", help, off, |ui| {
            let off = |path: &DataPathOwned| paths.contains(path).then_some("it is here already.");
            self.menu.ui(ui, "Adds this table for a step that takes several.", off)
        });
        if let Some(path) = chosen {
            self.entries.add(path, None);
        }
    }

    /// The steps of the modules in use, each to choose where it takes as many tables as are here.
    fn list_ui(&mut self, ui: &mut Ui) {
        let now = ui.input(|input| input.time);
        if self.listed.as_ref().is_none_or(|(at, _)| now - at >= LIST_AGAIN) {
            self.listed = Some((now, (self.modules)()));
        }
        let Some((_, modules)) = &self.listed else { return };
        let (count, is_open) = (self.entries.count(), self.entries.tables().is_some());
        let off = |step: &StepInfoOwned| match columns::spread(step, count) {
            Ok(_) => (!is_open).then(|| "a table is not open, as said above".to_owned()),
            Err(why) => Some(why),
        };
        let mut chosen = None;
        ScrollArea::vertical().id_salt("steps").auto_shrink([false; 2]).show(ui, |ui| {
            for module in modules {
                module_ui(ui, module);
                for (at, step) in module.offers.iter().enumerate() {
                    let label = sw_panels::shown_name(&step.label);
                    let about = sw_panels::shown(&step.about);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(ActionButton::new(label, about.clone()).disabled_because(off(step))).clicked() {
                            chosen = Some((module.clone(), at));
                        }
                        ui.muted_label(about);
                    });
                }
            }
        });
        if let Some((module, at)) = chosen {
            self.choose(module, at);
        }
    }

    /// Opens the view of the step that was chosen before the tables were there.
    fn open_chosen(&mut self) {
        if self.view.is_some() || self.entries.tables().is_none() {
            return;
        }
        let Some(name) = self.chosen.take() else { return };
        let modules = (self.modules)();
        let Some((module, at)) = name.among(&modules) else {
            self.unopened = Some("The step chosen is not in use any more. Choose one here.".to_owned());
            return;
        };
        let spread = module.offers.get(at).map(|step| columns::spread(step, self.entries.count()));
        match spread {
            Some(Err(why)) => self.unopened = Some(format!("The step chosen does not open: {why}.")),
            Some(Ok(_)) | None => self.choose(module.clone(), at),
        }
    }

    /// Opens the view of the step at `at` of `module`.
    fn choose(&mut self, module: StepModule, at: usize) {
        let Some(step) = module.offers.get(at).map(|step| step.id.clone()) else {
            return;
        };
        let Some(tables) = self.entries.tables() else { return };
        self.view = StepView::new(tables, module, at).map(Box::new);
        (self.told, self.unopened) = (None, None);
        self.target = Target::default();
        self.named = self.entries.first().map(|table| (table.at().path.clone(), step));
        self.name_result();
    }

    /// Has the name of the result follow the first table, once that is another one.
    fn follow_first(&mut self) {
        let (Some(first), Some((path, _))) = (self.entries.first(), &mut self.named) else {
            return;
        };
        if *path != first.at().path {
            *path = first.at().path.clone();
            self.name_result();
        }
    }

    /// Offers a name for the result: that of the first table with the step after it, and a number where that is in use.
    fn name_result(&mut self) {
        let (Some(table), Some((_, step))) = (self.entries.first(), &self.named) else {
            return;
        };
        let store = table.store();
        let first = format!("{} {step}", table.at().path.0.as_str());
        let numbered = (2..NAMES_MAX).map(|number| format!("{first} {number}"));
        let free = core::iter::once(first.clone()).chain(numbered).find(|path| store.path_value(path).is_none());
        self.target.follow(&free.unwrap_or(first));
    }

    /// The view of the step chosen, under the name for its result.
    fn view_ui(&mut self, ui: &mut Ui) {
        self.target_ui(ui);
        self.told_ui(ui);
        self.entries.awaited_ui(ui);
        let Some(view) = &mut self.view else { return };
        let wish = view.ui_among(ui, &self.reader, Some(&mut self.menu));
        self.entries.follow(view);
        self.follow_first();
        match wish {
            Some(StepWish::Keep(made)) => self.keep(&made),
            Some(StepWish::Add { input, path }) => self.entries.add(path, Some(input)),
            Some(StepWish::Close) => (self.view, self.listed) = (None, None),
            None => {}
        }
    }

    /// The name the result gets, and how far the run is that keeps it.
    fn target_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            self.target.ui(ui, &KEEP_AS);
            let stop = ActionButton::new("Stop keeping", "Ends the run that keeps the result. Nothing of it stays.");
            self.keeping.progress(ui, "Keeping the result", stop);
        });
    }

    /// Where the last result was kept, or why it was not.
    fn told_ui(&self, ui: &mut Ui) {
        match &self.told {
            Some(Ok(path)) => drop(notice(ui, Tone::Good, format!("Kept as {}.", sw_panels::shown(&path.0)))),
            Some(Err(why)) => drop(notice(ui, Tone::Crit, format!("The result was not kept: {}", sw_panels::shown(why)))),
            None => {}
        }
    }

    /// Begins to keep the result `made`.
    fn keep(&mut self, made: &StepMade) {
        self.told = None;
        if self.keeping.is_running() {
            self.told = Some(Err("another result is being kept. Wait for it to end.".to_owned()));
            return;
        }
        let first = made.inputs.first().map(|input| &input.table).or(self.entries.first().map(Followed::at));
        let Some(table) = first.cloned() else { return };
        match keep::recipe(made, &table).and_then(|recipe| Ok((recipe, self.target.path()?))) {
            Ok((recipe, path)) => {
                let target = (path, self.target.is_replacing);
                self.keeping.run(keep::run_of(recipe, table, target));
            }
            Err(why) => self.told = Some(Err(why)),
        }
    }

    /// Takes the end of the run that keeps a result.
    fn keep_went_on(&mut self, ctx: &egui::Context) {
        let Some(ended) = self.keeping.poll(ctx) else { return };
        let ended = ended.map_err(|refusal| refusal.beside(KEEP_AS.replace)).and_then(kept_at);
        if let Ok(path) = &ended {
            self.kept = Some(path.clone());
        }
        self.told = Some(ended);
    }
}

/// A step on tables in a tile. The layout keeps the paths of the tables, never the step.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepWidget {
    /// The first table; the only one that a layout of an older version has.
    path: Option<String>,
    /// The further tables.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    more: Vec<String>,
    /// The step chosen with the click that opened the tile; a layout never has it.
    #[serde(skip)]
    chosen: Option<StepName>,
    #[serde(skip)]
    panel: Option<StepPanel>,
    /// Tells the session in front in the tile's window.
    #[serde(skip)]
    session: Option<Session>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl StepWidget {
    /// A tile for a step on the tables at `paths`.
    #[must_use]
    pub fn of(paths: &[DataPathOwned]) -> Self {
        let mut tile = Self::default();
        tile.take_paths(paths.iter());
        tile
    }

    /// Notes the tables for the layout.
    fn take_paths<'a>(&mut self, paths: impl Iterator<Item = &'a DataPathOwned>) {
        let mut paths = paths.map(|path| path.0.to_string());
        self.path = paths.next();
        self.more = paths.collect();
    }

    /// The same tile, which opens with `step`, that a person just chose.
    #[must_use]
    pub fn with_step(self, step: StepName) -> Self {
        Self { chosen: Some(step), ..self }
    }

    fn made(&self, cx: &Context) -> Option<StepPanel> {
        // the first one decides whether there is a tile; a further one that is no path is left out
        let first = DataPathOwned(MaxLen::new(self.path.clone()?).ok()?);
        let more = self
            .more
            .iter()
            .take(TABLES_MAX)
            .filter_map(|path| MaxLen::new(path.clone()).ok().map(DataPathOwned));
        let paths = core::iter::once(first).chain(more).collect();
        let api = sw_panels::api(cx, &self.home)?;
        let commands = sw_panels::commands(cx)?;
        let reader = Reader::new(api.runtime().clone(), commands.tasks());
        let modules = move || commands.modules_in_use().steps;
        Some(StepPanel::new(api, reader, InFront::of(cx)?, modules, paths))
    }
}

impl EntryTile for StepWidget {
    type Panel = StepPanel;
    const EMPTY: &'static str = "Pick one table or more on the Data page and click Run a step to open it here";
    const DRAW: fn(&mut StepPanel, &mut Ui) = StepPanel::ui;
    const TAKE_KEPT: fn(&mut StepPanel) -> Option<DataPathOwned> = StepPanel::take_kept;

    fn has_entry(&self) -> bool {
        self.path.is_some()
    }

    fn panel(&mut self) -> Option<&mut StepPanel> {
        self.panel.as_mut()
    }

    fn session(&self) -> Option<SessionId> {
        self.session.as_ref().map(|session| session())
    }
}

#[typetag::serde]
impl Widget for StepWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let chosen = self.chosen.take();
        self.panel = self.made(cx).map(|panel| StepPanel { chosen, ..panel });
        self.session = sw_panels::commands(cx).map(|commands| Box::new(move || commands.focused()) as Session);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let of = |panel: &StepPanel| format!("{TITLE}: {}", panel.entries.names());
        self.panel.as_ref().map_or_else(|| TITLE.to_owned(), of).into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        entry_tile::ui(self, ui);
        if let Some(panel) = self.panel.take() {
            self.take_paths(panel.paths());
            self.panel = Some(panel);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "A step on tables of the project: the steps there are, or one with its settings and its result.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
