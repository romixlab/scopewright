//! The view of a step (DATA-17): its settings as a form, and what it makes of a table in that table's plot. And the tiles on
//! an entry of the project that run steps: one step, or a recipe of several (DATA-20).
//!
//! - `columns`: which columns go in, proposed by role and kind.
//! - `run`: the runs on a thread of their own, the newest in the place of the one before.
//! - `layers`: what came out as columns beside those that went in, by their relation.
//! - `drawn`: the settings a person draws in the plot.
//! - `panel` and `found`: the controls beside the plot, and what the step found.
//! - `tile` and `keep`: the view in a tile over an entry of the project, and its result kept there.
//! - `recipe`: the panel of a recipe in a tile; `entry_tile`: what both tiles do in a frame.

mod columns;
mod drawn;
mod entry_tile;
mod found;
mod keep;
mod layers;
mod panel;
mod recipe;
mod run;
mod tile;

use columns::Choice;
use drawn::Setting;
use egui::{Layout, Rect, Ui, UiBuilder, vec2};
use eventfull_dataset::Column;
use eventfull_dataset_view::Across;
use eventfull_module_api::GroupValueOwned;
use eventfull_table_api::{MadeByOwned, NoteOwned};
use layers::Layers;
pub use recipe::RecipeWidget;
use run::{Done, End, Fault, Question, Runner, Subject};
use std::sync::Arc;
use std::time::Duration;
use sw_data_ui::{DrawnOn, OpenTable, PlotView, Reader, show_entry};
use sw_module_form::ModuleForm;
use sw_modules::StepModule;
use sw_step_run::Made;
pub use tile::{StepPanel, StepWidget};

/// How often the progress of a run is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// The width of the controls beside the plot, in points.
const PANEL: f32 = 320.0;
/// The most of the width that the controls take.
const PANEL_SHARE: f32 = 0.45;
/// Below this width, in points, the controls stand over the plot.
const NARROW: f32 = 560.0;
/// The height of the view in a place without an end of its own, in points.
const HEIGHT: f32 = 480.0;

/// What a person asks of whoever shows a [StepView]. The view itself stores nothing.
#[derive(Debug, Clone)]
pub enum StepWish {
    /// To keep what the step made.
    Keep(Box<StepMade>),
    /// To close the view.
    Close,
}

/// What a step made of a table, and all it takes to make it again.
#[derive(Debug, Clone)]
pub struct StepMade {
    /// The module, its version, the step and every setting.
    pub by: MadeByOwned,
    /// What the person set, a JSON object by group and field as the commands take it; empty for the module's own values.
    pub settings: String,
    /// The columns that went in.
    pub inputs: Vec<StepInput>,
    /// The tables, bands, marks, figures and notes.
    pub made: Arc<Made>,
    /// What the step said before it began.
    pub forewarned: Vec<NoteOwned>,
}

/// The columns that went into one input of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepInput {
    /// The input, 0 the first of the step.
    pub input: u16,
    /// The names of the columns, each with the need it was for.
    pub columns: Vec<(String, u16)>,
}

/// A result in view.
struct Shown {
    question: Arc<Question>,
    done: Box<Done>,
}

/// What waits for the threads of a window: made in the first frame.
struct Work {
    plot: PlotView,
    runner: Runner,
}

/// Where the runs stand against what is set now.
enum State {
    /// Nothing can run yet, and why.
    Blocked(String),
    Running,
    Stopped,
    Failed,
    /// The result in view is of what is set.
    Current,
}

/// A step tried on a table: its columns and settings, and what it makes of the table in the table's plot.
///
/// Each change runs the step on the whole table, on a thread of its own. The newest one takes the place of a run that goes;
/// the last result stays in view until the new one is there.
pub struct StepView {
    subject: Arc<Subject>,
    choice: Choice,
    form: ModuleForm,
    /// What the form holds, as the module takes it.
    settings: Result<Vec<GroupValueOwned>, String>,
    drawn: Vec<Setting>,
    /// The drawn setting whose handles are in the plot.
    drawing: usize,
    /// Whether a run may start while the pointer is down. On the web a run holds the page, so it waits for the drag's end.
    follows_drag: bool,
    work: Option<Work>,
    /// The question asked last; `None` where the next one is to run in any case.
    asked: Option<Question>,
    is_stopped: bool,
    shown: Option<Shown>,
    layers: Layers,
    /// Why the run of a question made nothing.
    fault: Option<(Arc<Question>, Fault)>,
}

impl StepView {
    /// The view of the step at `step` among those of `module`, on `table`. `None` where the module has no such step.
    pub fn new(table: OpenTable, module: StepModule, step: usize) -> Option<Self> {
        let info = module.offers.get(step)?.clone();
        let choice = Choice::proposed(&info, table.source.columns());
        let drawn = Setting::all(&info);
        let form = ModuleForm::new(&module.groups, &info.settings);
        let form = drawn.iter().fold(form, |form, setting| form.drawn(&setting.group, &setting.field));
        let layers = Layers::of_input(&table, &info, &choice.given(&info).unwrap_or_default());
        Some(Self {
            settings: form.values(),
            subject: Arc::new(Subject { table, module, info }),
            choice,
            form,
            drawn,
            drawing: 0,
            follows_drag: !cfg!(target_arch = "wasm32"),
            work: None,
            asked: None,
            is_stopped: false,
            shown: None,
            layers,
            fault: None,
        })
    }

    /// The same step with the same settings on `table`, its columns proposed anew.
    fn moved_to(&self, table: OpenTable) -> Option<Self> {
        let Subject { module, info, .. } = &*self.subject;
        let step = module.offers.iter().position(|offered| offered.id == info.id)?;
        let mut moved = Self::new(table, module.clone(), step)?;
        moved.form.set_own(self.form.own().clone());
        moved.settings = moved.form.values();
        Some(moved)
    }

    /// A frame of the view in the room `ui` has; never waits. It reads and runs on the threads of `reader`, that of the
    /// first frame for as long as it is open. What the person asks of the caller.
    pub fn ui(&mut self, ui: &mut Ui, reader: &Reader) -> Option<StepWish> {
        let mut work = self.work.take().unwrap_or_else(|| self.begun(reader));
        self.take(&mut work);
        let (beside, room) = halves(ui);
        let layout = Layout::top_down(egui::Align::Min);
        let builder = UiBuilder::new().id_salt("step-panel").max_rect(beside).layout(layout);
        let wish = ui.scope_builder(builder, |ui| self.panel(ui, &mut work)).inner;
        let builder = UiBuilder::new().id_salt("step-plot").max_rect(room).layout(layout);
        ui.scope_builder(builder, |ui| self.plot(ui, &mut work.plot));
        self.follow(ui, &mut work.runner);
        self.work = Some(work);
        wish
    }

    /// The plot of what goes in, before anything ran.
    fn begun(&self, reader: &Reader) -> Work {
        let mut plot = PlotView::new(reader.clone(), self.subject.table.clone());
        if !self.layers.all.is_empty() {
            plot.set_spec(self.layers.spec(None));
        }
        Work { plot, runner: Runner::new(reader.clone()) }
    }

    /// What is asked by the columns and settings of now, or why nothing can be.
    fn question(&self) -> Result<Question, String> {
        let given = self.choice.given(&self.subject.info)?;
        Ok(Question {
            given,
            settings: self.settings.clone()?,
            rows: self.subject.table.source.row_count(),
        })
    }

    fn state(&self, wanted: &Result<Question, String>, runner: &Runner) -> State {
        let wanted = match wanted {
            Ok(wanted) => wanted,
            Err(why) => return State::Blocked(why.clone()),
        };
        if runner.is_running() {
            State::Running
        } else if self.fault.as_ref().is_some_and(|(question, _)| **question == *wanted) {
            State::Failed
        } else if self.is_current(wanted) {
            State::Current
        } else if self.is_stopped {
            State::Stopped
        } else {
            // a change of this frame, which runs at its end
            State::Running
        }
    }

    /// Whether the result in view is that of `wanted`.
    fn is_current(&self, wanted: &Question) -> bool {
        self.shown.as_ref().is_some_and(|shown| *shown.question == *wanted)
    }

    /// Takes the run that ended.
    fn take(&mut self, work: &mut Work) {
        let Some(answer) = work.runner.poll() else {
            return;
        };
        match answer.end {
            // a refusal of what was set before the person stopped says nothing of what is set now
            End::Stopped if self.is_stopped => self.fault = None,
            End::Stopped => {}
            End::Failed(fault) => {
                if self.asked.as_ref() == Some(&*answer.question) {
                    self.fault = Some((answer.question, fault));
                }
            }
            End::Done(done) => {
                self.fault = None;
                self.lay(&mut work.plot, done.layers.clone());
                self.shown = Some(Shown { question: answer.question, done });
            }
        }
    }

    /// Draws `layers` in the place of those before.
    fn lay(&mut self, plot: &mut PlotView, layers: Layers) {
        let spec = layers.spec(plot.spec().map(|spec| (&self.layers, spec)));
        plot.set_table(layers.table.clone());
        plot.set_spec(spec);
        self.layers = layers;
    }

    /// Runs what is set now, if it was not asked already.
    fn follow(&mut self, ui: &Ui, runner: &mut Runner) {
        let Ok(wanted) = self.question() else {
            runner.stop();
            self.asked = None;
            return;
        };
        if runner.is_running() {
            ui.ctx().request_repaint_after(LOOK_AGAIN);
        }
        let asked = self.asked.as_ref();
        // a table that grows faster than the step runs would stop every run, and new rows do not undo a stop
        let is_growth = asked.is_some_and(|asked| wanted.is_grown_from(asked)) && (runner.is_running() || self.is_stopped);
        let is_held = !self.follows_drag && ui.input(|input| input.pointer.any_down());
        if asked == Some(&wanted) || is_growth || is_held {
            return;
        }
        runner.ask(Arc::clone(&self.subject), wanted.clone());
        self.asked = Some(wanted);
        self.is_stopped = false;
        ui.ctx().request_repaint_after(LOOK_AGAIN);
    }

    /// The column that `setting` is drawn along, where one is chosen.
    fn across(&self, setting: &Setting) -> Option<&Column> {
        let (input, need) = setting.across;
        let picks = self.choice.0.get(usize::from(input)).filter(|picks| picks.is_used)?;
        let at = picks.needs.get(usize::from(need))?.first()?;
        self.subject.table.source.columns().get(*at).ok()
    }

    /// The plot, with the handles of the drawn setting that is chosen.
    fn plot(&mut self, ui: &mut Ui, plot: &mut PlotView) {
        let setting = self.drawn.get(self.drawing);
        let handles = setting.and_then(|setting| self.drawable(setting, plot));
        plot.draw_on(handles);
        plot.ui(ui);
        let drawn = plot.drawn();
        if let (Some(setting), Some(drawn)) = (setting, drawn) {
            self.form.set(&setting.group, &setting.field, Some(drawn::to_value(&drawn)));
            self.settings = self.form.values();
        }
    }

    /// `setting` as the plot takes it; `None` where the plot has another axis across, or the setting another unit.
    fn drawable(&self, setting: &Setting, plot: &PlotView) -> Option<DrawnOn> {
        let column = self.across(setting)?;
        let is_across = matches!(&plot.spec()?.across, Across::Column(name) if *name == column.name);
        let value = setting.read(self.form.value(&setting.group, &setting.field), column.unit.symbol());
        let fits = is_across && value.unit() == column.unit.symbol();
        fits.then_some(DrawnOn { value, items_max: setting.items_max })
    }

    /// What is in view, for the caller to keep.
    fn made(&self) -> Option<StepMade> {
        let Shown { question, done } = self.shown.as_ref()?;
        let Subject { table, module, info } = &*self.subject;
        let columns = table.source.columns();
        let name = |at| columns.get(at).map(|column| column.name.clone()).unwrap_or_default();
        let inputs = question.given.iter().map(|given| StepInput {
            input: given.input,
            columns: given.columns.iter().map(|(at, need)| (name(*at), *need)).collect(),
        });
        Some(StepMade {
            by: MadeByOwned {
                module: module.id.clone(),
                version: module.version.clone(),
                entry: info.id.clone(),
                settings: question.settings.clone(),
            },
            settings: self.form.text(),
            inputs: inputs.collect(),
            made: Arc::clone(&done.made),
            forewarned: done.forewarned.clone(),
        })
    }
}

/// The room of the controls and that of the plot.
fn halves(ui: &Ui) -> (Rect, Rect) {
    let mut room = ui.available_rect_before_wrap();
    if !room.height().is_finite() {
        room.set_height(HEIGHT);
    }
    let gap = ui.spacing().item_spacing;
    if room.width() < NARROW {
        let (over, under) = room.split_top_bottom_at_fraction(0.5);
        return (over, Rect::from_min_max(under.min + vec2(0.0, gap.y), under.max));
    }
    let (beside, plot) = room.split_left_right_at_x(room.left() + PANEL.min(room.width() * PANEL_SHARE));
    (beside, Rect::from_min_max(plot.min + vec2(gap.x, 0.0), plot.max))
}

#[cfg(test)]
mod tests;
