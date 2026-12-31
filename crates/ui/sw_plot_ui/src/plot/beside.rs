//! What a plot has beside its spec: curves of other tables, the scale and the shift of each curve. The spec of eventfull has
//! no room for them, so a [Plan] keeps them, and the plot reads the tables as it lays them out.

use super::read::Tables;
use super::{Overlay, words};
use crate::kind::others::Others;
use crate::open::OpenTable;
use crate::reading::{Reader, Reading};
use eventfull_dataset::Unit;
use eventfull_dataset_view::PlotSpec;
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_chart_tables::Other;
use sw_plot_curves::{Added, Edit, Found, Laid, Leveled, Plan, table_name, unit_of};
use ww_api::prelude::MaxLen;

/// The plan of a plot, with the tables of the project that it is laid out over.
pub(super) struct Beside {
    reader: Reader,
    pub(super) others: Others,
    pub(super) plan: Plan,
    /// The new lifts, or why there are none, and what they are of.
    leveling: Reading<(Laid, Result<Leveled, String>)>,
}

impl Beside {
    pub(super) fn new(reader: Reader, project: Option<Weak<Store>>) -> Self {
        Self {
            others: Others::new(&reader, project),
            leveling: Reading::new(reader.clone()),
            reader,
            plan: Plan::default(),
        }
    }

    /// The same curves for a picture, which opens nothing itself.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn still(&self, reader: Reader) -> Self {
        Self {
            others: self.others.still(&reader),
            plan: Plan::of(self.plan.curves().clone()),
            ..Self::new(reader, None)
        }
    }

    /// The other tables are those of `project`; the same one is looked at again.
    pub(super) fn set_project(&mut self, project: Option<Weak<Store>>) {
        let is_same = match (&self.others.project(), &project) {
            (Some(before), Some(now)) => before.ptr_eq(now),
            (before, now) => before.is_none() && now.is_none(),
        };
        if is_same {
            self.others.look_again();
        } else {
            self.others = Others::new(&self.reader, project);
        }
    }

    /// The tables of `spec` over `own` with what is beside it; `None` where the own table alone is drawn as it is.
    pub(super) fn arrange(&mut self, own: &OpenTable, spec: &PlotSpec) -> Option<Tables> {
        let opened = self.others.opened();
        let laid = self.plan.arrange(&own.source, spec, |path| found(opened, path))?;
        Tables::of_laid(own, laid)
    }

    /// Makes `change`; the side axes of `spec` fit where it moves curves.
    pub(super) fn apply(&mut self, change: Edit, spec: &mut PlotSpec) {
        if let Some((laid, level)) = self.plan.apply(change, spec) {
            self.leveling.ask(move || {
                let leveled = laid.level(level).map_err(|why| words::said(&why));
                Ok((laid, leveled))
            });
        }
    }

    /// Takes what was read since the last frame, the tables that were opened and the new lifts; whether the plot is another
    /// one since.
    pub(super) fn poll(&mut self, spec: &mut PlotSpec) -> bool {
        let is_other = self.others.read(&self.plan.tables());
        let is_leveled = match self.leveling.poll() {
            Some(Ok((laid, leveled))) => self.plan.level(&laid, leveled, spec),
            // a read that did not run at all says so where the points are read
            Some(Err(_)) | None => false,
        };
        is_other || is_leveled
    }

    /// The table of `added`, where it is open.
    pub(super) fn opened(&self, added: &Added) -> Option<&OpenedTable> {
        let other = self.others.opened().iter().find(|other| other.path == added.table)?;
        other.table.as_ref().ok()
    }

    /// The unit of the curve `added`, where its table is open.
    pub(super) fn unit_of(&self, added: &Added) -> Unit {
        let table = self.opened(added);
        table.map(|table| unit_of(table.columns(), &added.column)).unwrap_or_default()
    }
}

/// A table that is open.
type OpenedTable = Arc<dyn eventfull_dataset::TableSource>;

/// The table at `path` among those that were opened.
fn found(opened: &[Other], path: &str) -> Found {
    let Some(other) = opened.iter().find(|other| other.path == path) else {
        return Found::Opening;
    };
    match &other.table {
        _ if other.is_gone() => Found::Gone,
        Ok(table) => Found::Open(Arc::clone(table)),
        Err(why) => Found::Failed(format!("Its table can't be read: {why}.")),
    }
}

impl Tables {
    /// The tables of `laid`, the plot of `own` with curves of others. `None` for a path longer than any of a project.
    fn of_laid(own: &OpenTable, laid: Laid) -> Option<Self> {
        // the line of a limit would lie at the values, the curve does not
        let mut limits = (*own.limits).clone();
        limits.columns.retain(|limit| !laid.is_lifted(limit.column()));
        limits.masks.retain(|mask| !laid.is_lifted(mask.columns().1));
        let mut tables = laid.tables.iter();
        let first = OpenTable::new(own.at.clone(), Arc::clone(&tables.next()?.view)).with_limits(limits);
        let others = tables.map(|table| {
            let path = table.path.clone()?;
            let legend = table_name(&path).to_owned();
            let at = DataRefOwned {
                place: own.at.place.clone(),
                path: DataPathOwned(MaxLen::new(path).ok()?),
            };
            Some(Overlay { legend, table: OpenTable::new(at, Arc::clone(&table.view)) })
        });
        let overlays = others.collect::<Option<Vec<_>>>()?;
        Some(Self::of(first, overlays, Some(laid)))
    }

    /// Whether the table `table` has the curve `curve`: each of a family does, else one alone.
    pub(super) fn draws(&self, table: usize, curve: usize) -> bool {
        self.laid.as_ref().is_none_or(|laid| laid.draws(table, curve))
    }

    /// Which look the curve `curve` of the table `table` has, of a plot of `curves` curves.
    pub(super) fn look_of(&self, curves: usize, table: usize, curve: usize) -> u64 {
        let place = self.laid.as_ref().map(|laid| laid.place_of(curve));
        place.unwrap_or(table * curves + curve) as u64
    }

    /// Whether no table before the table `at` is the same one: two curves of a table share its rows.
    pub(super) fn is_first(&self, at: usize) -> bool {
        self.get(at).is_some_and(|table| !self.all().take(at).any(|before| before.at == table.at))
    }

    /// Whether both draw the same of the same tables; `None` where neither is laid out.
    pub(super) fn is_laid_as(&self, other: &Self) -> Option<bool> {
        match (&self.laid, &other.laid) {
            (None, None) => None,
            (Some(a), Some(b)) => Some(self.own.at == other.own.at && a.is_same(b)),
            _ => Some(false),
        }
    }
}
