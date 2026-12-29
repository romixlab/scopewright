//! What a person chose of a plot beside its spec, and what became of it with the tables that are open.

use crate::axes::Axes;
use crate::curves::{Added, Curves, Lift, Which, table_name};
use crate::laid::{Arranged, Found, Laid, Standing, arrange};
use crate::level::{Level, Leveled};
use crate::{from_kept, to_keep};
use eventfull_dataset::{Columns, TableSource, Unit};
use eventfull_dataset_view::{CurveSpec, PlotSpec, Scale, Side};
use std::sync::Arc;

/// One change of what is beside the spec.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// The curve joins the plot.
    Add(Added),
    /// The added curve at the place is this now.
    Change(usize, Added),
    /// The added curve leaves.
    Remove(usize),
    /// The curve is drawn so far from its values.
    Lift(Which, Lift),
    /// All curves of an axis are lifted against each other.
    Level(Level),
    /// Every curve lies at its values again.
    Reset,
}

/// The curves of a plot beside its spec, laid out over the tables that are open.
#[derive(Default)]
pub struct Plan {
    curves: Curves,
    /// What became of each of the curves added; none before the first look.
    standings: Vec<Standing>,
    /// The curves added that are drawn.
    specs: Vec<CurveSpec>,
    laid: Option<Laid>,
    /// What the last levelling could not do, in sentences.
    said: Vec<String>,
    /// The document for the layout; empty for the plot a table opens with.
    kept: String,
    /// Why the document of the layout can't be read. It stays until the person changes the plot.
    unread: Option<String>,
}

impl Plan {
    /// The plan of `curves`, not laid out yet.
    pub fn of(curves: Curves) -> Self {
        Self { curves, ..Self::default() }
    }

    /// The curves of other tables and the lifts.
    pub fn curves(&self) -> &Curves {
        &self.curves
    }

    /// What became of the curve added at `place`.
    pub fn standing(&self, place: usize) -> &Standing {
        self.standings.get(place).unwrap_or(&Standing::Opening)
    }

    /// The axes of `spec` over a table of `columns`, with the curves added that are drawn.
    pub fn axes(&self, columns: &Columns, spec: &PlotSpec) -> Axes {
        let mut axes = Axes::of(columns, spec);
        let laid = self.laid.iter().flat_map(|laid| &laid.curves);
        laid.for_each(|curve| axes.stand(curve.side, &curve.unit));
        axes
    }

    /// The paths of the other tables, each once.
    pub fn tables(&self) -> Vec<&str> {
        let mut tables: Vec<&str> = Vec::new();
        for added in self.curves.added() {
            if !tables.contains(&added.table.as_str()) {
                tables.push(&added.table);
            }
        }
        tables
    }

    /// `spec` with the curves added that are drawn.
    pub fn laid_spec(&self, spec: &PlotSpec) -> PlotSpec {
        let mut spec = spec.clone();
        spec.curves.extend(self.specs.iter().cloned());
        spec
    }

    /// Lays the curves out over the table `own` and those that `find` gives, as [arrange] does. `None` where the own table
    /// alone is drawn as it is.
    pub fn arrange(&mut self, own: &Arc<dyn TableSource>, spec: &PlotSpec, find: impl Fn(&str) -> Found) -> Option<Laid> {
        let Arranged { laid, specs, standings } = arrange(own, spec, &self.curves, find);
        (self.laid, self.standings) = (laid, standings);
        let laid = self.laid.clone().filter(|laid| !laid.is_plain());
        self.specs = if laid.is_some() { specs } else { Vec::new() };
        laid
    }

    /// Makes `change`, and lets the side axes of `spec` fit where it moves curves. Gives the levelling it asks for, which reads
    /// the tables: [Self::level] takes its answer.
    pub fn apply(&mut self, change: Edit, spec: &mut PlotSpec) -> Option<(Laid, Level)> {
        self.said.clear();
        match change {
            Edit::Add(added) => {
                self.curves.add(added);
            }
            Edit::Change(place, added) => {
                let before = self.curves.added_mut(place)?;
                let is_moved = before.side != added.side;
                *before = added;
                if !is_moved {
                    return None;
                }
            }
            Edit::Remove(place) => self.curves.remove(place),
            Edit::Lift(which, lift) => self.curves.set_lift(&which, lift),
            Edit::Reset => self.curves.reset(),
            Edit::Level(level) => return Some((self.laid.clone()?, level)),
        }
        fit_sides(spec);
        None
    }

    /// Takes what the levelling of `of` gave, or why it failed; whether the plot is another one since. Curves that changed
    /// meanwhile are left as they are.
    pub fn level(&mut self, of: &Laid, leveled: Result<Leveled, String>, spec: &mut PlotSpec) -> bool {
        if !self.laid.as_ref().is_some_and(|laid| laid.is_same(of)) {
            return false;
        }
        match leveled {
            Ok(Leveled { lifts, stays }) => {
                lifts.iter().for_each(|(which, lift)| self.curves.set_lift(which, *lift));
                let stays = stays.iter().map(|name| format!("{name} has no value above 0, so it is not scaled."));
                self.said = stays.collect();
                fit_sides(spec);
            }
            Err(why) => self.said = vec![format!("The heights of the curves can't be read: {why}.")],
        }
        true
    }

    /// Whether two curves or more are drawn at `side`.
    fn has_several_at(&self, side: Side) -> bool {
        let laid = self.laid.iter().flat_map(|laid| &laid.curves);
        laid.filter(|curve| curve.side == side).nth(1).is_some()
    }

    /// Why the curves of `spec` can't be lifted by `level`, as the end of a sentence; `None` where they can.
    pub fn level_off(&self, level: Level, spec: &PlotSpec) -> Option<&'static str> {
        let sides = [(Side::Left, spec.left.scale), (Side::Right, spec.right.scale)];
        let mut several = sides.into_iter().filter(|(side, _)| self.has_several_at(*side)).peekable();
        if several.peek().is_none() {
            Some("no axis has two curves. Put another one on it first.")
        } else if level == Level::Stack && several.any(|(_, scale)| scale == Scale::Log) {
            Some("a shift is no distance on a log axis. Make the axis linear first.")
        } else {
            None
        }
    }

    /// The column that lies across for the curve added at `place`, where it is drawn.
    pub fn across_of(&self, place: usize) -> Option<&str> {
        let laid = self.laid.as_ref()?;
        let curve = laid.curves.iter().find(|curve| curve.added == Some(place))?;
        laid.tables.get(curve.table)?.across.as_deref()
    }

    /// What is not drawn or not done, in sentences. The names in them come from whoever made the tables.
    pub fn left_out(&self) -> Vec<String> {
        let unread = self.unread.iter();
        let unread =
            unread.map(|why| format!("The plot saved with this tile cannot be read: {why}. It is kept until the plot is changed."));
        let off = self.curves.added().iter().zip(&self.standings).filter_map(|(added, standing)| match standing {
            Standing::Gone => Some(format!("{} is not drawn. Its table is gone from the project.", added.name())),
            Standing::Off(why) => Some(format!("{} is not drawn. {why}", added.name())),
            Standing::Drawn | Standing::Hidden | Standing::Opening => None,
        });
        unread.chain(off).chain(self.said.iter().cloned()).collect()
    }

    /// The plot as a layout keeps it, as [Self::keep] wrote it last; empty for the one a table opens with.
    pub fn kept(&self) -> &str {
        &self.kept
    }

    /// Takes the plot of a layout; `None` for one that can't be read, which is kept as it is.
    pub fn read(&mut self, json: &str) -> Option<PlotSpec> {
        match from_kept(json) {
            Ok((spec, curves)) => {
                self.curves = curves;
                Some(spec)
            }
            Err(why) => {
                (self.kept, self.unread) = (json.to_owned(), Some(why.to_string()));
                None
            }
        }
    }

    /// A person changed the plot to `spec`: a document that could not be read is let go, and so are the lifts of curves that
    /// left.
    pub fn changed(&mut self, spec: &PlotSpec) {
        self.unread = None;
        self.curves.retain_own(|column| spec.curves.iter().any(|curve| curve.column == column));
    }

    /// Writes down the plot `spec` of a table with `columns`, for the layout.
    pub fn keep(&mut self, spec: &PlotSpec, columns: &Columns) {
        if self.unread.is_some() {
            return;
        }
        let is_first = self.curves.is_empty() && crate::first_plot(columns).is_ok_and(|first| first == *spec);
        // names and finite numbers: there is nothing in it that JSON can't write
        self.kept = if is_first {
            String::new()
        } else {
            to_keep(spec, &self.curves).unwrap_or_default()
        };
    }
}

impl Added {
    /// What it is called: `runs/cold, gain`.
    pub fn name(&self) -> String {
        format!("{}, {}", table_name(&self.table), self.column)
    }
}

impl Lift {
    /// `name` with how its curve, of a column in `unit`, is lifted: `gain (x 0.5, + 200 mV)`.
    pub fn name(self, name: &str, unit: &Unit) -> String {
        self.text(unit).map_or_else(|| name.to_owned(), |text| format!("{name} ({text})"))
    }
}

/// The axes at the sides fit what is drawn.
fn fit_sides(spec: &mut PlotSpec) {
    (spec.left.range, spec.right.range) = (None, None);
}
