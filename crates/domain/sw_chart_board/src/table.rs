//! The charts of tables.

use crate::Described;
use sw_api_types::ProjectId;
use sw_chart_tables::TableChart;

/// A chart of a table: the project that holds the table, and the chart.
#[derive(Clone, Debug, PartialEq)]
pub struct TableSpec {
    /// The project: every one has paths of its own.
    pub project: ProjectId,
    /// The chart, which names its table.
    pub chart: TableChart,
}

impl Described for TableSpec {
    /// The project, and the path of the table in it.
    type At = (ProjectId, String);

    fn at(&self) -> Option<Self::At> {
        Some((self.project, self.chart.table()?.to_owned()))
    }
}
