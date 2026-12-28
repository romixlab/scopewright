//! A step on an entry of the project in a tile (DATA-17): the steps there are, then the view of the one chosen, and a name
//! under which its result is kept.
//!
//! The layout keeps the entry and never the step: a step of a program starts by a person's click alone, not with the app.

use super::keep;
use super::{StepMade, StepView, StepWish};
use crate::entry_tile::{self, EntryTile};
use crate::followed::{Followed, InFront, Look, Opened};
use crate::open::{OpenTable, name_of};
use crate::reading::Reader;
use egui::{Id, ScrollArea, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_modules::StepModule;
use sw_panels::{Api, WidgetKind};
use sw_recipe_ui::{RecipeWork, StepName, Target, TargetWords, kept_at, module_ui};
use ve_theme::props::{hint, notice};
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
    about: "A step on a table of the project, such as a fit or a filter, with its settings and its result in one plot",
    traits: &[],
    spawn: |_source| Box::new(StepWidget::default()),
});

/// Tells the modules of steps in use now.
type Modules = Box<dyn Fn() -> Vec<StepModule> + Send>;

/// Tells the session in front in a window.
type Session = Box<dyn Fn() -> SessionId + Send>;

/// What the tile shows.
enum Shown {
    Opening,
    Gone,
    /// A grid or a file, on which no step runs.
    NoTable,
    /// A table, and the step chosen for it.
    Table(OpenTable, Option<Box<StepView>>),
}

/// A step on the entry at one path of the project in front.
pub struct StepPanel {
    followed: Followed,
    reader: Reader,
    modules: Modules,
    /// The modules in the list, and when they were asked.
    listed: Option<(f64, Vec<StepModule>)>,
    shown: Shown,
    target: Target,
    keeping: RecipeWork,
    /// The step chosen before the tile opened, until the table is there.
    chosen: Option<StepName>,
    /// That step was not in use when the tile opened.
    is_gone: bool,
    /// Where the last result was kept, or why it was not.
    told: Option<Result<DataPathOwned, String>>,
    /// A result kept that nobody took yet.
    kept: Option<DataPathOwned>,
}

impl StepPanel {
    /// Steps out of `modules` on the entry at `path` of the project that `in_front` tells. It is followed and its results are
    /// kept through `api`, and read through `reader`.
    pub fn new(
        api: Api,
        reader: Reader,
        in_front: InFront,
        modules: impl Fn() -> Vec<StepModule> + Send + 'static,
        path: DataPathOwned,
    ) -> Self {
        Self {
            keeping: RecipeWork::new(api.clone()),
            chosen: None,
            is_gone: false,
            followed: Followed::new(api, reader.clone(), in_front, path),
            reader,
            modules: Box::new(modules),
            listed: None,
            shown: Shown::Opening,
            target: Target::default(),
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

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        for look in self.followed.poll(ui.ctx()) {
            self.take(look);
        }
        self.open_chosen();
        self.keep_went_on(ui.ctx());
        self.followed.failed_ui(ui);
        match &self.shown {
            Shown::Opening if self.followed.has_failed() => {}
            Shown::Opening => drop(hint(ui, "Opening…")),
            Shown::Gone => self.followed.gone_ui(ui),
            Shown::NoTable => drop(hint(ui, "A step runs on a table, and this entry is none.")),
            Shown::Table(_, None) => {
                self.told_ui(ui);
                if self.is_gone {
                    notice(ui, Tone::Warn, "The step chosen is not in use any more. Choose one here.");
                }
                self.list_ui(ui);
            }
            Shown::Table(_, Some(_)) => self.view_ui(ui),
        }
    }

    /// Shows what is new at the path. A program with the network is not run on another table than the one the person chose
    /// it for.
    fn take(&mut self, look: Look) {
        self.shown = match (look, core::mem::replace(&mut self.shown, Shown::Opening)) {
            (Look::Same, before) => before,
            (Look::Gone, _) => Shown::Gone,
            (Look::Other(Opened::Grid(_) | Opened::File(_)), _) => Shown::NoTable,
            (Look::Other(Opened::Table(rows)), before) => {
                let table = OpenTable::new(self.followed.at().clone(), rows);
                let view = match before {
                    Shown::Table(_, Some(view)) if !view.subject.module.has_network => view.moved_to(table.clone()),
                    _ => None,
                };
                Shown::Table(table, view.map(Box::new))
            }
        };
    }

    /// The steps of the modules in use, each to choose.
    fn list_ui(&mut self, ui: &mut Ui) {
        let now = ui.input(|input| input.time);
        if self.listed.as_ref().is_none_or(|(at, _)| now - at >= LIST_AGAIN) {
            self.listed = Some((now, (self.modules)()));
        }
        let Some((_, modules)) = &self.listed else { return };
        let mut chosen = None;
        ScrollArea::vertical().id_salt("steps").auto_shrink([false; 2]).show(ui, |ui| {
            for module in modules {
                module_ui(ui, module);
                for (at, step) in module.offers.iter().enumerate() {
                    let label = sw_panels::shown_name(&step.label);
                    let about = sw_panels::shown(&step.about);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(ActionButton::new(label, about.clone())).clicked() {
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

    /// Opens the view of the step that was chosen before the tile was there.
    fn open_chosen(&mut self) {
        if !matches!(self.shown, Shown::Table(_, None)) {
            return;
        }
        let Some(name) = self.chosen.take() else { return };
        let modules = (self.modules)();
        match name.among(&modules) {
            Some((module, at)) => self.choose(module.clone(), at),
            None => self.is_gone = true,
        }
    }

    /// Opens the view of the step at `at` of `module`.
    fn choose(&mut self, module: StepModule, at: usize) {
        let Shown::Table(table, view) = &mut self.shown else { return };
        let Some(step) = module.offers.get(at).map(|step| step.id.clone()) else {
            return;
        };
        *view = StepView::new(table.clone(), module, at).map(Box::new);
        (self.told, self.is_gone) = (None, false);
        self.target = self.free_name(&step);
    }

    /// The name of the table with that of the `step` after it, and a number where that is in use.
    fn free_name(&self, step: &str) -> Target {
        let store = self.followed.store();
        let table = self.followed.at().path.0.as_str();
        let first = format!("{table} {step}");
        let numbered = (2..NAMES_MAX).map(|number| format!("{first} {number}"));
        let free = core::iter::once(first.clone()).chain(numbered).find(|path| store.path_value(path).is_none());
        Target::at(&free.unwrap_or(first), false)
    }

    /// The view of the step chosen, under the name for its result.
    fn view_ui(&mut self, ui: &mut Ui) {
        self.target_ui(ui);
        self.told_ui(ui);
        let Shown::Table(_, slot) = &mut self.shown else { return };
        let Some(view) = slot else { return };
        match view.ui(ui, &self.reader) {
            Some(StepWish::Keep(made)) => self.keep(&made),
            Some(StepWish::Close) => {
                *slot = None;
                self.listed = None;
            }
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
        match keep::recipe(made).and_then(|recipe| Ok((recipe, self.target.path()?))) {
            Ok((recipe, path)) => {
                let target = (path, self.target.is_replacing);
                self.keeping.run(keep::run_of(recipe, self.followed.at().clone(), target));
            }
            Err(why) => self.told = Some(Err(why)),
        }
    }

    /// Takes the end of the run that keeps a result.
    fn keep_went_on(&mut self, ctx: &egui::Context) {
        let Some(ended) = self.keeping.poll(ctx) else { return };
        let ended = ended.map_err(|refusal| refusal.why).and_then(kept_at);
        if let Ok(path) = &ended {
            self.kept = Some(path.clone());
        }
        self.told = Some(ended);
    }
}

/// A step on an entry in a tile. The layout keeps the entry's path, never the step.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepWidget {
    path: Option<String>,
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
    /// A tile for a step on the entry at `path`.
    #[must_use]
    pub fn of(path: &DataPathOwned) -> Self {
        Self { path: Some(path.0.to_string()), ..Self::default() }
    }

    /// The same tile, which opens with `step`, that a person just chose.
    #[must_use]
    pub fn with_step(self, step: StepName) -> Self {
        Self { chosen: Some(step), ..self }
    }

    fn made(&self, cx: &Context) -> Option<StepPanel> {
        let path = DataPathOwned(MaxLen::new(self.path.clone()?).ok()?);
        let api = sw_panels::api(cx, &self.home)?;
        let commands = sw_panels::commands(cx)?;
        let reader = Reader::new(api.runtime().clone(), commands.tasks());
        let modules = move || commands.modules_in_use().steps;
        Some(StepPanel::new(api, reader, InFront::of(cx)?, modules, path))
    }
}

impl EntryTile for StepWidget {
    type Panel = StepPanel;
    const EMPTY: &'static str = "Pick a table on the Data page and click Run a step to open it here";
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
        let of = |panel: &StepPanel| format!("{TITLE}: {}", name_of(panel.followed.at()));
        self.panel.as_ref().map_or_else(|| TITLE.to_owned(), of).into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        entry_tile::ui(self, ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "A step on a table of the project: the steps there are, or one with its settings and its result.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
