//! A step on an entry of the project in a tile (DATA-17): the steps there are, then the view of the one chosen, and a name
//! under which its result is kept.
//!
//! The layout keeps the entry and never the step: a step of a program starts by a person's click alone, not with the app.

use super::keep::{self, Keeping};
use super::{StepMade, StepView, StepWish};
use crate::followed::{Followed, InFront, Look, Opened};
use crate::open::{OpenTable, name_of};
use crate::reading::Reader;
use egui::{Id, ScrollArea, TextEdit, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DATA_PATH_MAX, DataPathOwned, DataRoot, SessionId};
use sw_modules::StepModule;
use sw_panels::{Api, WidgetKind};
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const STEP: &str = "data-step";
/// The tab's title while the tile has no entry.
const TITLE: &str = "Step";
/// How often the list of steps is made again while it shows, in seconds: the person may allow a program meanwhile.
const LIST_AGAIN: f64 = 1.0;
/// The width of the field of the result's name, in points.
const NAME_WIDTH: f32 = 260.0;
/// How many names with a number after them are tried for a result.
const NAMES_MAX: u32 = 1000;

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

/// The name a result gets.
#[derive(Default)]
struct Target {
    /// The path after `data/`, as typed.
    name: String,
    /// It takes the place of what lies there.
    is_replacing: bool,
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
    keeping: Keeping,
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
            keeping: Keeping::new(api.clone()),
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

    /// Where a result was kept since the last call.
    pub fn take_kept(&mut self) -> Option<DataPathOwned> {
        self.kept.take()
    }

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        for look in self.followed.poll(ui.ctx()) {
            self.take(look);
        }
        self.keep_went_on(ui.ctx());
        self.followed.failed_ui(ui);
        match &self.shown {
            Shown::Opening if self.followed.has_failed() => {}
            Shown::Opening => drop(hint(ui, "Opening…")),
            Shown::Gone => self.followed.gone_ui(ui),
            Shown::NoTable => drop(hint(ui, "A step runs on a table, and this entry is none.")),
            Shown::Table(_, None) => {
                self.told_ui(ui);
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

    /// Opens the view of the step at `at` of `module`.
    fn choose(&mut self, module: StepModule, at: usize) {
        let Shown::Table(table, view) = &mut self.shown else { return };
        let Some(step) = module.offers.get(at).map(|step| step.id.clone()) else {
            return;
        };
        *view = StepView::new(table.clone(), module, at).map(Box::new);
        self.told = None;
        self.target = Target { name: self.free_name(&step), is_replacing: false };
    }

    /// The name of the table with that of the `step` after it, and a number where that is in use.
    fn free_name(&self, step: &str) -> String {
        let store = self.followed.store();
        let table = self.followed.at().path.0.as_str();
        let first = format!("{table} {step}");
        let numbered = (2..NAMES_MAX).map(|number| format!("{first} {number}"));
        let free = core::iter::once(first.clone()).chain(numbered).find(|path| store.path_value(path).is_none());
        let path = free.unwrap_or(first);
        path.strip_prefix(DataRoot::Data.prefix()).unwrap_or(&path).to_owned()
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
            let label = ui.label("Keep as");
            ui.muted_label(DataRoot::Data.prefix());
            let edit = TextEdit::singleline(&mut self.target.name)
                .id_salt("step-result")
                .char_limit(DATA_PATH_MAX)
                .desired_width(NAME_WIDTH);
            let field = ui.add(edit).labelled_by(label.id);
            Tip::new("Keep as")
                .text("The name of the result in the project. A / makes a folder: fits/sample 1")
                .show(field);
            let replace = ui.check(&mut self.target.is_replacing, "Replace");
            Tip::new("Replace")
                .text("Takes the place of what has this name. That stays as an older version. Off, a name in use is refused")
                .show(replace);
            if !self.keeping.is_running() {
                return;
            }
            let done = self.keeping.done().map_or(0, |done| done.get() / 10);
            ui.muted_label(format!("Keeping the result: {done} %"));
            let stop = ActionButton::new("Stop keeping", "Ends the run that keeps the result. Nothing of it stays.");
            if ui.add(stop).clicked() {
                self.keeping.stop();
            }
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
                self.keeping.begin(recipe, self.followed.at().clone(), target);
            }
            Err(why) => self.told = Some(Err(why)),
        }
    }

    /// Takes the end of the run that keeps a result.
    fn keep_went_on(&mut self, ctx: &egui::Context) {
        let Some(ended) = self.keeping.poll(ctx) else { return };
        if let Ok(path) = &ended {
            self.kept = Some(path.clone());
        }
        self.told = Some(ended);
    }
}

impl Target {
    /// The path typed. The command says what else is wrong with one.
    fn path(&self) -> Result<DataPathOwned, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("give it a name first.".to_owned());
        }
        let path = MaxLen::new(format!("{}{name}", DataRoot::Data.prefix()));
        path.map(DataPathOwned).map_err(|_too_long| "its name is too long.".to_owned())
    }
}

/// The name of `module` over its steps, and where the table goes.
fn module_ui(ui: &mut Ui, module: &StepModule) {
    ui.horizontal_wrapped(|ui| {
        let name = ui.strong(sw_panels::shown_name(&module.label));
        let text = format!("Version {}", sw_panels::shown_name(&module.version));
        Tip::new("The module").text(text).show(name);
        if module.has_network {
            let told = ui.strong("has the network");
            Tip::new("The network")
                .text("A program you allowed to open connections. It gets the columns that go into its step and may send them on")
                .show(told);
        } else if module.is_program {
            ui.muted_label("a program");
        }
    });
}

/// A step on an entry in a tile. The layout keeps the entry's path, never the step.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepWidget {
    path: Option<String>,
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

    fn made(&self, cx: &Context) -> Option<StepPanel> {
        let path = DataPathOwned(MaxLen::new(self.path.clone()?).ok()?);
        let api = sw_panels::api(cx, &self.home)?;
        let commands = sw_panels::commands(cx)?;
        let reader = Reader::new(api.runtime().clone(), commands.tasks());
        let modules = move || commands.modules_in_use().steps;
        Some(StepPanel::new(api, reader, InFront::of(cx)?, modules, path))
    }
}

#[typetag::serde]
impl Widget for StepWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = self.made(cx);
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
        if self.path.is_none() {
            sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
            ui.muted_label("Pick a table on the Data page and click Run a step to open it here");
            return;
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), StepPanel::ui);
        let kept = self.panel.as_mut().and_then(StepPanel::take_kept);
        if let (Some(path), Some(session)) = (kept, &self.session) {
            crate::show_entry(ui.ctx(), session(), path);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "A step on a table of the project: the steps there are, or one with its settings and its result.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
