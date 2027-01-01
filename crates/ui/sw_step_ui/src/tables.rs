//! The tables a step runs on, each known by a number of its own while the view is open.

use eventfull_dataset::RowCount;
use sw_api::sw_api_types::DataRefOwned;
use sw_api::sw_items::recipe::RECIPE_INPUTS_MAX;
use sw_plot_ui::OpenTable;

/// Most tables of a view: a result kept names no more.
pub(super) const TABLES_MAX: usize = RECIPE_INPUTS_MAX;

/// The number of a table in a view. A table that takes the place of another at its path has another one, so nothing found in
/// the old rows is taken for the new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TableId(pub(super) u32);

/// A table of the view.
#[derive(Clone)]
pub(super) struct Taken {
    pub(super) id: TableId,
    pub(super) table: OpenTable,
    /// Why it can't go into a run any more, where it can't: what lies at its path now is none, or nothing does.
    pub(super) lost: Option<String>,
}

/// The tables of a view, the one the others are laid beside first.
#[derive(Clone)]
pub(super) struct Tables {
    all: Vec<Taken>,
    next: u32,
}

impl Tables {
    /// `tables` in their order.
    pub(super) fn new(tables: Vec<OpenTable>) -> Self {
        let mut taken = Self { all: Vec::new(), next: 0 };
        for table in tables {
            taken.push(table);
        }
        taken
    }

    pub(super) fn all(&self) -> &[Taken] {
        &self.all
    }

    pub(super) fn first(&self) -> Option<&Taken> {
        self.all.first()
    }

    pub(super) fn get(&self, id: TableId) -> Option<&OpenTable> {
        self.all.iter().find(|taken| taken.id == id).map(|taken| &taken.table)
    }

    /// The table at `at`.
    pub(super) fn find(&self, at: &DataRefOwned) -> Option<TableId> {
        self.all.iter().find(|taken| taken.table.at == *at).map(|taken| taken.id)
    }

    /// Adds `table` at the end.
    pub(super) fn push(&mut self, table: OpenTable) -> TableId {
        let id = self.number();
        self.all.push(Taken { id, table, lost: None });
        id
    }

    /// Puts `table` in the place of the one at its path: the number of that and the new one.
    pub(super) fn renew(&mut self, table: OpenTable) -> Option<(TableId, TableId)> {
        let place = self.all.iter().position(|taken| taken.table.at == table.at)?;
        let new = self.number();
        let taken = self.all.get_mut(place)?;
        let old = taken.id;
        *taken = Taken { id: new, table, lost: None };
        Some((old, new))
    }

    /// Notes `why` the table at `at` can't go into a run any more.
    pub(super) fn lose(&mut self, at: &DataRefOwned, why: &str) {
        if let Some(taken) = self.all.iter_mut().find(|taken| taken.table.at == *at) {
            taken.lost = Some(why.to_owned());
        }
    }

    /// Keeps the tables that `is_used` names.
    pub(super) fn retain(&mut self, is_used: impl Fn(TableId) -> bool) {
        self.all.retain(|taken| is_used(taken.id));
    }

    /// The name of the table `id`, as a person reads it.
    pub(super) fn name(&self, id: TableId) -> String {
        self.get(id).map(OpenTable::name).unwrap_or_default()
    }

    /// How many rows the table `id` has now.
    pub(super) fn rows(&self, id: TableId) -> RowCount {
        self.get(id).map_or(RowCount::new(0), |table| table.source.row_count())
    }

    fn number(&mut self) -> TableId {
        let id = TableId(self.next);
        self.next += 1;
        id
    }
}
