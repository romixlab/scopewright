//! Tables that differ in their conditions alone, laid over each other (DATA-10).
//!
//! [found] says which tables go together and what each is called, [reads] reads them off the frame, [head] draws what
//! stands over the plot.

mod found;
mod head;
mod reads;

use crate::controls::{self, Tool};
use crate::open::OpenTable;
use crate::plot::{Overlay, PlotView, add_curve, heights, turn_fine_lines, view_group};
use crate::reading::{Reader, Reading};
use egui::Ui;
use eventfull_dataset::{Columns, Role, TableSource, TableState};
use eventfull_dataset_view::PlotSpec;
use head::Change;
use reads::{Apart, Compared, Question, Tried};
use std::sync::Arc;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How often tables that grow are looked at for rows that their differences lack.
const GROWTH_LOOK: Millis<u32> = Millis::new(250);

/// What the plot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The tables one over the other.
    Overlay,
    /// Each table less the reference.
    Difference,
}

/// A table of the family.
struct Member {
    table: OpenTable,
    /// What sets it apart: `85 °C`.
    legend: String,
    is_ticked: bool,
    /// Why the plot can't draw it.
    failed: Option<String>,
}

/// A column that can be compared.
struct Comparable {
    name: String,
    /// Its name and unit, fit to show: `loss (W)`.
    title: String,
}

/// The plot in view.
struct Drawn {
    view: PlotView,
    mode: Mode,
    /// The table the plot was made for, the first in the legend.
    own: Arc<dyn TableSource>,
    legends: Vec<String>,
}

/// How a plot that is no longer in view was looked at.
struct Look {
    spec: PlotSpec,
    /// The columns of its own table: a range is in their units.
    columns: Columns,
}

/// Tables with the same columns, one over the other in one plot, or each as its difference to one of them.
pub struct FamilyView {
    reader: Reader,
    title: String,
    remark: Option<String>,
    /// At most [found::MEMBERS_MAX].
    members: Vec<Member>,
    rest: Vec<String>,
    unseen: Count<Item, u64>,
    mode: Mode,
    /// The member that the others are compared to.
    reference: usize,
    comparable: Vec<Comparable>,
    /// The name of the column compared; `None` until the first comparison.
    column: Option<String>,
    drawn: Option<Drawn>,
    overlay_look: Option<Look>,
    difference_look: Option<Look>,
    trying: Reading<Tried>,
    /// The columns that every member was last tried for.
    tried: Vec<String>,
    comparing: Reading<Compared>,
    compared: Option<Compared>,
    /// Why a read did not run at all.
    failed: Option<String>,
}

impl FamilyView {
    /// The family that `table` is in among `others`; `None` when it is in none. No table is in two.
    ///
    /// `others` may name `table` itself; it counts once. Of more than 32 tables the first 32 are drawn, `table` always
    /// among them, and the others are named. A table of more than 64 conditions is in no family.
    pub fn new(reader: Reader, table: OpenTable, others: &[OpenTable]) -> Option<Self> {
        let comparable = comparable(table.source.columns());
        let found = found::find(table, others)?;
        let members = found.members.into_iter().map(|kin| Member {
            table: kin.table,
            legend: kin.legend,
            is_ticked: true,
            failed: None,
        });
        let mut view = Self {
            title: format!("Overlay by {}", found.by),
            remark: found.remark,
            members: members.collect(),
            rest: found.rest,
            unseen: found.unseen,
            mode: Mode::Overlay,
            reference: found.own,
            comparable,
            column: None,
            drawn: None,
            overlay_look: None,
            difference_look: None,
            trying: Reading::new(reader.clone()),
            tried: Vec::new(),
            comparing: Reading::new(reader.clone()),
            compared: None,
            failed: None,
            reader,
        };
        view.redraw();
        Some(view)
    }

    /// What the button that opens it says: `Overlay by temperature`.
    pub fn title(&self) -> String {
        self.title.clone()
    }

    /// The plot in view, of the tables or of their differences; `None` while there is nothing to draw.
    pub fn plot(&self) -> Option<&PlotView> {
        self.drawn.as_ref().map(|drawn| &drawn.view)
    }

    /// What the plot's legend calls the tables in it, in its order: `25 °C`, `85 °C`.
    pub fn legends(&self) -> &[String] {
        self.drawn.as_ref().map_or(&[], |drawn| drawn.legends.as_slice())
    }

    /// A frame of the family in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll();
        // a difference is held and does not grow, so its plot looks for no rows
        if self.mode == Mode::Difference && self.is_growing() {
            ui.ctx().request_repaint_after(GROWTH_LOOK.into());
        }
        self.bar(ui);
        if let Some(change) = head::ui(self, ui) {
            self.apply(change);
        }
        let ticks = head::ticks(self);
        let ticked = match &mut self.drawn {
            Some(drawn) => {
                drawn.view.set_ticks(Some(ticks));
                drawn.view.body(ui);
                drawn.view.take_tick()
            }
            None => {
                ui.label(self.nothing_drawn());
                None
            }
        };
        if let Some(at) = ticked {
            self.apply(Change::Tick(at));
        }
        self.try_members();
    }

    /// The bar over the plot: what the family compares, then what its plot has.
    fn bar(&mut self, ui: &mut Ui) {
        let mut groups = head::groups(self);
        groups.extend(match &self.drawn {
            Some(drawn) => drawn.view.groups(ui.ctx()),
            None => {
                let why = || Some("no table is drawn. Tick one first.".to_owned());
                vec![add_curve(why()), heights([why(), why(), why()]), view_group(ui.ctx(), why(), None)]
            }
        });
        let mut change = None;
        let clicked = controls::bar(ui, "family", &groups, &mut |ui, tool| match tool {
            Tool::Reference => change = head::references(self, ui).or(change.take()),
            Tool::Column => change = head::columns(self, ui).or(change.take()),
            tool => {
                if let Some(drawn) = &mut self.drawn {
                    drawn.view.tool_menu(ui, tool);
                }
            }
        });
        if let Some(tool) = clicked {
            match (head::asked(tool), &mut self.drawn) {
                (Some(asked), _) => change = Some(asked),
                (None, Some(drawn)) => drawn.view.pick(ui.ctx(), tool),
                (None, None) if tool == Tool::FineLines => turn_fine_lines(ui.ctx()),
                (None, None) => {}
            }
        }
        if let Some(change) = change {
            self.apply(change);
        }
    }

    /// Takes what was read since the last frame.
    fn poll(&mut self) {
        match self.trying.poll() {
            Some(Ok(tried)) if tried.columns == self.tried => self.take_tried(tried),
            Some(Err(why)) => self.failed = Some(reads::reason(&why)),
            Some(Ok(_)) | None => {}
        }
        match self.comparing.poll() {
            Some(Ok(compared)) if Some(&compared.question) == self.question().as_ref() => {
                self.compared = Some(compared);
                if self.mode == Mode::Difference {
                    if !self.comparing.is_reading() {
                        // a table that was ticked while this was read may not be in it
                        self.ask_differences();
                    }
                    self.redraw();
                }
            }
            Some(Err(why)) => self.failed = Some(reads::reason(&why)),
            Some(Ok(_)) | None => {}
        }
    }

    /// Takes the members that can't be read off the plot; the others stay, and all of them where none can be read.
    fn take_tried(&mut self, tried: Tried) {
        let mut is_changed = false;
        for (member, failed) in self.members.iter_mut().zip(tried.failed) {
            is_changed |= member.failed.is_some() != failed.is_some();
            member.failed = failed;
        }
        if is_changed && self.mode == Mode::Overlay {
            self.redraw();
        }
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Tick(at) => {
                if let Some(member) = self.members.get_mut(at) {
                    member.is_ticked = !member.is_ticked;
                }
            }
            Change::Show(mode) => {
                self.mode = mode;
                if self.column.is_none() {
                    self.column = self.first_column();
                }
            }
            Change::Reference(at) => self.reference = at,
            Change::Column(name) => self.column = Some(name),
            Change::ReadAgain => {
                self.failed = None;
                self.compared = None;
                self.tried.clear();
                self.members.iter_mut().for_each(|member| member.failed = None);
            }
        }
        if self.mode == Mode::Difference {
            self.ask_differences();
        }
        self.redraw();
    }

    /// The column to compare first: that of the plot's first curve, else the first there is.
    fn first_column(&self) -> Option<String> {
        let curves = self.plot().and_then(PlotView::spec).map_or(&[][..], |spec| spec.curves.as_slice());
        let drawn = curves.iter().map(|curve| &curve.column);
        let mut drawn = drawn.filter(|name| self.comparable.iter().any(|column| column.name == **name));
        drawn.next().or_else(|| self.comparable.first().map(|column| &column.name)).cloned()
    }

    fn question(&self) -> Option<Question> {
        Some(Question { reference: self.reference, column: self.column.clone()? })
    }

    /// The members that are compared to the reference: every other one that is ticked.
    fn wanted(&self) -> impl Iterator<Item = (usize, &Member)> {
        let reference = self.reference;
        let others = self.members.iter().enumerate().filter(move |(at, _)| *at != reference);
        others.filter(|(_, member)| member.is_ticked)
    }

    /// Asks for the differences that are not here yet. Those of another question go at once: they would stand under a
    /// wrong name.
    fn ask_differences(&mut self) {
        let Some(question) = self.question() else {
            return;
        };
        self.compared.take_if(|compared| compared.question != question);
        let is_here = self.compared.as_ref().is_some_and(|compared| match &compared.outcome {
            Ok(apart) => self.wanted().all(|(at, _)| apart.of(at).is_some()),
            Err(_) => true,
        });
        let others: Vec<_> = self.wanted().map(|(at, member)| (at, Arc::clone(&member.table.source))).collect();
        let Some(reference) = self.members.get(self.reference).map(|member| Arc::clone(&member.table.source)) else {
            return;
        };
        if is_here || others.is_empty() {
            return;
        }
        self.failed = None;
        self.comparing.ask(move || Ok(reads::compare(question, &*reference, &others)));
    }

    /// Asks once for each choice of columns which members can be read in them.
    fn try_members(&mut self) {
        let Some(drawn) = self.drawn.as_ref().filter(|drawn| drawn.mode == Mode::Overlay) else {
            return;
        };
        // a plot of columns that are not there says so itself, and no table is to blame
        let Some(spec) = drawn.view.spec().filter(|spec| spec.check(drawn.own.columns()).is_ok()) else {
            return;
        };
        let columns = reads::columns_of(spec);
        if columns == self.tried {
            return;
        }
        self.tried = columns;
        let spec = spec.clone();
        let sources: Vec<_> = self.members.iter().map(|member| Arc::clone(&member.table.source)).collect();
        self.trying.ask(move || Ok(reads::try_each(&sources, &spec)));
    }

    /// What came of comparing the member `at`, while it is asked for.
    fn apart(&self, at: usize) -> Option<&Result<Apart, String>> {
        self.compared.as_ref()?.outcome.as_ref().ok()?.of(at)
    }

    /// What the plot is to show, the first in the legend first.
    fn layers(&self) -> Vec<Overlay> {
        match self.mode {
            Mode::Overlay => {
                let ticked = || self.members.iter().filter(|member| member.is_ticked);
                // where none can be read the plot stays: its menus are the way to columns that can
                let is_none_readable = ticked().all(|member| member.failed.is_some());
                let readable = ticked().filter(|member| is_none_readable || member.failed.is_none());
                let layer = |member: &Member| Overlay { legend: member.legend.clone(), table: member.table.clone() };
                readable.map(layer).collect()
            }
            Mode::Difference => {
                let layer = |(at, member): (usize, &Member)| {
                    let apart = self.apart(at)?.as_ref().ok()?;
                    let source = Arc::clone(&apart.table) as Arc<dyn TableSource>;
                    // Its rows are those of the member, so what is picked in one is picked in the other. Its columns are
                    // not: those picked are places in the member's table, and a plot leaves them alone.
                    let table = OpenTable::new(member.table.at.clone(), source);
                    Some(Overlay { legend: member.legend.clone(), table })
                };
                self.wanted().filter_map(layer).collect()
            }
        }
    }

    /// Puts [Self::layers] into the plot. It is made anew where another table is the first, and looks as it did.
    fn redraw(&mut self) {
        let mut layers = self.layers().into_iter();
        let Some(first) = layers.next() else {
            self.put_away();
            return;
        };
        let overlays: Vec<Overlay> = layers.collect();
        let stays = self.drawn.as_ref().is_some_and(|drawn| Arc::ptr_eq(&drawn.own, &first.table.source));
        if !stays {
            self.put_away();
        }
        let legends = std::iter::once(&first).chain(&overlays).map(|layer| layer.legend.clone()).collect();
        let mut drawn = self.drawn.take().unwrap_or_else(|| self.plot_of(first.table));
        drawn.legends = legends;
        drawn.view.set_overlays(first.legend, overlays);
        self.drawn = Some(drawn);
    }

    /// Takes the plot out of view and keeps how it was looked at.
    fn put_away(&mut self) {
        let Some(drawn) = self.drawn.take() else {
            return;
        };
        let columns = drawn.own.columns().clone();
        let look = drawn.view.spec().cloned().map(|spec| Look { spec, columns });
        match drawn.mode {
            Mode::Overlay => self.overlay_look = look,
            Mode::Difference => self.difference_look = look,
        }
    }

    /// A plot of `table` that looks as the last one of this mode did, where that fits its columns.
    fn plot_of(&self, table: OpenTable) -> Drawn {
        let look = match self.mode {
            Mode::Overlay => &self.overlay_look,
            Mode::Difference => &self.difference_look,
        };
        let own = Arc::clone(&table.source);
        let mut view = PlotView::new(self.reader.clone(), table);
        if let Some(look) = look.as_ref().filter(|look| look.spec.check(own.columns()).is_ok()) {
            let mut spec = look.spec.clone();
            if look.columns != *own.columns() {
                // a range is in the units of the table it was set on
                for axis in [&mut spec.bottom, &mut spec.left, &mut spec.right] {
                    axis.range = None;
                }
            }
            view.set_spec(spec);
        }
        Drawn { view, mode: self.mode, own, legends: Vec::new() }
    }

    /// Whether rows may come to the reference or to a table that is compared to it.
    fn is_growing(&self) -> bool {
        let mut compared = self.wanted().map(|(_, member)| member).chain(self.members.get(self.reference));
        compared.any(|member| member.table.source.state() == TableState::Growing)
    }

    /// Whether a table has rows that its difference does not.
    fn has_grown(&self) -> bool {
        let Some(Ok(aparts)) = self.compared.as_ref().map(|compared| &compared.outcome) else {
            return false;
        };
        let reference = self.members.get(self.reference);
        reference.is_some_and(|member| member.table.source.row_count() > aparts.reference_rows)
            || self.wanted().any(|(at, member)| {
                let apart = aparts.of(at).and_then(|apart| apart.as_ref().ok());
                apart.is_some_and(|apart| member.table.source.row_count() > apart.table.row_count())
            })
    }

    /// What stands in the plot's place while there is none.
    fn nothing_drawn(&self) -> &'static str {
        match self.mode {
            Mode::Overlay => "Tick a table to draw it.",
            Mode::Difference if self.wanted().next().is_none() => "Tick a table besides the reference to compare it.",
            Mode::Difference if self.comparing.is_reading() => "The differences are being worked out.",
            Mode::Difference => "There is no difference to draw.",
        }
    }
}

/// The columns of numbers that were not set, but measured or computed: what tables are compared in.
fn comparable(columns: &Columns) -> Vec<Comparable> {
    let measured = columns.iter().filter(|column| column.is_number() && column.role == Role::Measured);
    let comparable = measured.map(|column| Comparable {
        name: column.name.clone(),
        title: sw_panels::shown_name(&column.title()),
    });
    comparable.collect()
}
