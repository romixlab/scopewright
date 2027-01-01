//! What a person draws for a step of a recipe (DATA-20): the plot of the table that the step gets, with the rows, the handles
//! and the fields of the view of a step.
//!
//! The table is the one the recipe runs on, one the step names, or what the steps before it make, which run while the plot is
//! open. Where there is none, what is drawn stays and is typed in fields.

use crate::before::{Before, On, Question, State};
use crate::columns::{Given, Picked};
use crate::drawings::{Drawings, Ground};
use crate::drawn::{Setting, to_value};
use crate::layers::Layers;
use crate::opened::{Entry, Lies};
use crate::tables::{TableId, Tables};
use egui::{Ui, vec2};
use eventfull_dataset::{ColumnIndex, Columns};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_items::recipe::{RecipeInputOwned, RecipeTableOwned};
use sw_data_ui::{Followed, InFront};
use sw_module_form::ModuleForm;
use sw_panels::Api;
use sw_plot_ui::{DrawnFields, DrawnOn, OpenTable, PlotView, Reader, name_of};
use sw_recipe_ui::{DrawnSettings, DrawnStep, StepName};
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tone};
use ww_api::prelude::MaxLen;

/// How high the plot is among the steps, in points.
const HEIGHT: f32 = 320.0;
/// What is said while the plot is not that of the table the step gets now.
const OLDER: &str = "The plot shows the table from before.";

/// The project whose tables are drawn on.
struct Project {
    api: Api,
    reader: Reader,
    in_front: Arc<InFront>,
}

/// Draws the settings of the steps of a recipe, one plot at a time.
pub(super) struct RecipePlot {
    project: Project,
    open: Option<Open>,
}

impl RecipePlot {
    /// No plot is open yet. Tables of the project that `in_front` tells are followed through `api` and read through `reader`.
    pub(super) fn new(api: Api, reader: Reader, in_front: InFront) -> Self {
        let project = Project { api, reader, in_front: Arc::new(in_front) };
        Self { project, open: None }
    }
}

impl DrawnSettings for RecipePlot {
    fn opened(&self) -> Option<u64> {
        self.open.as_ref().map(|open| open.key)
    }

    fn close(&mut self) {
        self.open = None;
    }

    fn ui(&mut self, ui: &mut Ui, step: &DrawnStep<'_>, form: &mut ModuleForm) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| open.key == step.key) else {
            let mut drawings = Drawings::new(step.info, None);
            let is_changed = drawings.ui(ui, form, None);
            let title = format!("Open the plot of {}", step.name);
            let button =
                ActionButton::new(title, "Shows the table that goes into the step, to draw on it. The steps before it run for that.");
            if ui.add(button).clicked() {
                drawings.chosen = Some(0);
            }
            if let Some(chosen) = drawings.chosen {
                self.open = Some(Open::new(&self.project, step.key, chosen));
            }
            return is_changed;
        };
        let is_changed = open.ui(ui, &self.project, step, form);
        let button = ActionButton::new(format!("Close the plot of {}", step.name), "Closes the plot. What is drawn stays.");
        if ui.add(button).clicked() {
            self.open = None;
        }
        is_changed
    }
}

/// Why the plot is not that of the table the step gets now.
enum Told {
    /// It comes by itself.
    Busy(&'static str),
    /// It does not, for this reason.
    Off(String),
    /// The steps before it run by a click.
    Waits(Question),
}

/// The table that goes into a step.
struct GoesIn {
    /// Its path, or that of the table it is made of.
    path: DataPathOwned,
    /// The steps before make it.
    is_made: bool,
}

impl GoesIn {
    /// The one for the `input` of `step`, or why there is none, in a sentence.
    fn of(step: &DrawnStep<'_>, input: u16) -> Result<Self, &'static str> {
        let named = step.inputs.iter().find(|named| named.input.get() == input);
        let is_on_hand = step.inputs.is_empty() && input == 0;
        match named.map(|named| &named.table) {
            Some(RecipeTableOwned::At(path)) => {
                let path = MaxLen::new(path.as_str().to_owned());
                let path = path.map_err(|_too_long| "The name of the table that goes in is too long.")?;
                Ok(Self { path: DataPathOwned(path), is_made: false })
            }
            Some(RecipeTableOwned::Unknown(_)) => Err("A newer version of the app knows the table that goes in."),
            None if !is_on_hand => Err("No table goes into the step for this. Add one to see its plot."),
            Some(RecipeTableOwned::OnHand) | None => {
                let path = step.on.cloned().ok_or("Choose the table that the recipe runs on to see the plot.")?;
                Ok(Self { path, is_made: step.before.iter().any(|before| before.is_on) })
            }
        }
    }
}

/// The table in the plot, and which of its columns go into the step.
struct Laid {
    /// What the step named then.
    inputs: Vec<RecipeInputOwned>,
    given: Given,
    layers: Layers,
}

impl Laid {
    /// `table` as it goes into the `input` of `step`.
    fn new(step: &DrawnStep<'_>, input: u16, table: OpenTable) -> Option<Self> {
        let source = Arc::clone(&table.source);
        let tables = Tables::new(vec![table]);
        let id = tables.first()?.id;
        let columns = columns(step, (input, id), source.columns());
        let given = Given { input, table: id, columns };
        let layers = Layers::of_first(&tables, step.info, core::slice::from_ref(&given))?;
        Some(Self { inputs: step.inputs.to_vec(), given, layers })
    }

    /// Whether it is what `table` is in the `input` of `step`.
    fn is_of(&self, step: &DrawnStep<'_>, input: u16, table: &OpenTable) -> bool {
        self.given.input == input && self.inputs == step.inputs && Arc::ptr_eq(&self.layers.table.source, &table.source)
    }

    /// What `settings` are drawn on.
    fn ground(&self, settings: &[Setting]) -> Ground<'_> {
        let laid = self.layers.table.source.columns();
        let along = |setting: &Setting| {
            let (input, need) = setting.across;
            let mut given = self.given.columns.iter().filter(|_| self.given.input == input);
            let (at, _) = given.find(|(_, of)| *of == need)?;
            laid.get(*at).ok()
        };
        Ground {
            along: settings.iter().map(along).collect(),
            laid,
            unchosen: "The table in the plot has no column to draw it along.",
        }
    }
}

/// The columns that go into the `input` of `step`, each with its need: those it names, else those that suit best.
fn columns(step: &DrawnStep<'_>, (input, table): (u16, TableId), columns: &Columns) -> Vec<(ColumnIndex, u16)> {
    let named = step.inputs.iter().find(|named| named.input.get() == input);
    if let Some(named) = named.filter(|named| !named.columns.is_empty()) {
        let found = named
            .columns
            .iter()
            .filter_map(|column| Some((columns.find(&column.name).ok()?, column.need.get())));
        let mut found: Vec<_> = found.collect();
        found.sort_by_key(|(_, need)| *need);
        return found;
    }
    let info = step.info.inputs.get(usize::from(input));
    info.map(|info| Picked::new(info, table, columns).columns()).unwrap_or_default()
}

/// Whether a step before `step` that is on is of a program with the network.
fn sends(step: &DrawnStep<'_>) -> bool {
    step.before.iter().filter(|before| before.is_on).any(|before| {
        let id = StepName {
            module: before.module.as_str().to_owned(),
            step: before.step.as_str().to_owned(),
        };
        id.among(step.modules).is_some_and(|(module, _)| module.has_network)
    })
}

/// The plot of a step.
struct Open {
    /// The number of the step.
    key: u64,
    /// The setting whose handles are in the plot.
    chosen: usize,
    /// The table of the project that goes in, or that the steps before begin with.
    entry: Option<Entry>,
    /// Which table lies there, by a number: another one has the next.
    which: u64,
    before: Before,
    laid: Option<Laid>,
    plot: Option<PlotView>,
    /// The fields while there is no plot.
    fields: Option<DrawnFields>,
}

impl Open {
    fn new(project: &Project, key: u64, chosen: usize) -> Self {
        Self {
            key,
            chosen,
            entry: None,
            which: 0,
            before: Before::new(project.reader.clone()),
            laid: None,
            plot: None,
            fields: None,
        }
    }

    /// The rows of the settings, what keeps the plot from being that of now, and the plot, or fields without one. Whether a
    /// value changed.
    fn ui(&mut self, ui: &mut Ui, project: &Project, step: &DrawnStep<'_>, form: &mut ModuleForm) -> bool {
        let mut drawings = Drawings::new(step.info, Some(self.chosen));
        let input = drawings.all.get(self.chosen).map_or(0, |setting| setting.across.0);
        let told = self.follow(ui, project, step, input);
        let ground = self.laid.as_ref().map(|laid| laid.ground(&drawings.all));
        let is_cleared = drawings.ui(ui, form, ground.as_ref().zip(self.plot.as_mut()));
        if let Some(chosen) = drawings.chosen.filter(|chosen| *chosen != self.chosen) {
            (self.chosen, self.fields) = (chosen, None);
        }
        if let Some(question) = told.and_then(|told| said(ui, told, self.plot.is_some())) {
            self.before.ask(question, (project.in_front.store)(), step.modules);
        }
        let is_drawn = match ground.as_ref().zip(self.plot.as_mut()) {
            Some((ground, plot)) => {
                self.fields = None;
                let room = vec2(ui.available_width(), HEIGHT);
                let plot = |ui: &mut Ui| ui.allocate_ui(room, |ui| drawings.plot(ui, form, ground, plot)).inner;
                ui.push_id("recipe-plot", plot).inner
            }
            None => typed(ui, &mut self.fields, drawings.all.get(self.chosen), form),
        };
        is_cleared || is_drawn
    }

    /// Takes the table that goes into the `input` of `step` now into the plot, or says why it is not there.
    fn follow(&mut self, ui: &Ui, project: &Project, step: &DrawnStep<'_>, input: u16) -> Option<Told> {
        self.before.poll();
        let goes_in = match GoesIn::of(step, input) {
            Ok(goes_in) => goes_in,
            Err(why) => return Some(Told::Off(why.to_owned())),
        };
        let table = match self.opened(ui.ctx(), project, &goes_in.path) {
            Ok(table) => table,
            Err(told) => return Some(told),
        };
        let table = if goes_in.is_made {
            match self.made(ui, project, step, (&goes_in.path, &table)) {
                Ok(table) => table,
                Err(told) => return Some(told),
            }
        } else {
            self.before.stop();
            table
        };
        self.lay(project, step, input, table);
        None
    }

    /// The table at `path`, once it is open.
    fn opened(&mut self, ctx: &egui::Context, project: &Project, path: &DataPathOwned) -> Result<OpenTable, Told> {
        if self.entry.as_ref().is_some_and(|entry| entry.followed.at().path != *path) {
            self.entry = None;
            self.which += 1;
        }
        let entry = self.entry.get_or_insert_with(|| {
            let (api, reader) = (project.api.clone(), project.reader.clone());
            Entry::new(Followed::new(api, reader, Arc::clone(&project.in_front), path.clone()), None)
        });
        if entry.poll(ctx) {
            self.which += 1;
        }
        if let Some(table) = entry.table() {
            return Ok(table.clone());
        }
        let is_opening = matches!(entry.lies, Lies::Opening) && !entry.followed.has_failed();
        if is_opening {
            return Err(Told::Busy("The table is being opened."));
        }
        let name = name_of(entry.followed.at());
        Err(Told::Off(format!("{name}: {}", entry.off().unwrap_or_default())))
    }

    /// What the steps before `step` make of `table`, which lies at `path`. They run anew once something else goes into them.
    fn made(
        &mut self,
        ui: &Ui,
        project: &Project,
        step: &DrawnStep<'_>,
        (path, table): (&DataPathOwned, &OpenTable),
    ) -> Result<OpenTable, Told> {
        const RUNNING: &str = "The steps before it run.";
        let store = (project.in_front.store)();
        let on = On { path, which: self.which, rows: table.source.row_count() };
        let question = Question::new(&store, &on, step.before);
        match self.before.state(&question) {
            State::Made(table) => return Ok(table.clone()),
            State::Failed(why) => return Err(Told::Off(format!("A step before it made nothing. {why}"))),
            State::Running => return Err(Told::Busy(RUNNING)),
            State::Unasked if sends(step) => return Err(Told::Waits(question)),
            State::Unasked => {}
        }
        // a slider of a step before runs them once it is let go
        if !ui.input(|input| input.pointer.any_down()) {
            self.before.ask(question, store, step.modules);
        }
        Err(Told::Busy(RUNNING))
    }

    /// Puts `table` into the plot, where it is not there yet. What the person hid or zoomed stays so.
    fn lay(&mut self, project: &Project, step: &DrawnStep<'_>, input: u16, table: OpenTable) {
        if self.laid.as_ref().is_some_and(|laid| laid.is_of(step, input, &table)) {
            return;
        }
        let Some(laid) = Laid::new(step, input, table) else { return };
        let layers = &laid.layers;
        let plot = self.plot.get_or_insert_with(|| PlotView::new(project.reader.clone(), layers.table.clone()));
        let before = self.laid.as_ref().map(|laid| &laid.layers);
        let spec = layers.spec(before.zip(plot.spec()));
        plot.set_table(layers.table.clone());
        if !layers.all.is_empty() {
            plot.set_spec(spec);
        }
        self.laid = Some(laid);
    }
}

/// Says what was `told`, over a plot of before where one `is_there`. The question that a click lets run.
fn said(ui: &mut Ui, told: Told, is_there: bool) -> Option<Question> {
    let with_older = |text: &str| if is_there { format!("{text} {OLDER}") } else { text.to_owned() };
    match told {
        Told::Busy(text) => drop(hint(ui, with_older(text))),
        Told::Off(why) => drop(notice(ui, Tone::Warn, with_older(&why))),
        Told::Waits(question) => {
            notice(ui, Tone::Warn, with_older("A step before it belongs to a program with the network."));
            let button =
                ActionButton::new("Run the steps before", "Gives the program columns of the table, and shows what the steps make.");
            return ui.add(button).clicked().then_some(question);
        }
    }
    None
}

/// The fields of `setting`, which has no plot. Whether its value in `form` changed.
fn typed(ui: &mut Ui, fields: &mut Option<DrawnFields>, setting: Option<&Setting>, form: &mut ModuleForm) -> bool {
    let Some(setting) = setting else { return false };
    let on = DrawnOn {
        value: setting.read(form.value(&setting.group, &setting.field), ""),
        items_max: setting.items_max,
    };
    let fields = fields.get_or_insert_with(|| DrawnFields::new(on.clone()));
    let Some(drawn) = ui.push_id("recipe-fields", |ui| fields.ui(ui, on)).inner else {
        return false;
    };
    form.set(&setting.group, &setting.field, Some(to_value(&drawn)));
    true
}
