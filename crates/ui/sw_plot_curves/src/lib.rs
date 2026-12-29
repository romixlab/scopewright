//! Curves of other tables in the plot of a table, and the scale and the shift of each curve (DATA-5).
//!
//! - [Curves]: what a person added to a plot: columns of other tables ([Added]), and how each curve is lifted ([Lift]);
//! - [Axes]: which table and which column an axis takes, and why not;
//! - [arrange]: the tables as the plot of eventfull reads them. It draws each curve from each table by the same column
//!   names, so each table gets a view with all of them, empty where a curve is of another table;
//! - [first_plot]: the plot that a table opens with;
//! - [Plan]: all of that for one plot, with the changes a person makes ([Edit]);
//! - [Laid::level]: the scales that make the curves equally high, the shifts that stack them;
//! - [to_keep] and [from_kept]: the whole plot as a layout keeps it;
//! - [plot_to_keep] and [plot_from_kept]: a spec alone, as the command `data.plot` has it.
//!
//! A lift is for looks alone: a table never changes, and [LaidTable::plain] gives its own cells.

mod axes;
mod convert;
mod curves;
mod first;
mod keep;
mod laid;
mod level;
mod plan;
mod view;

pub use axes::Axes;
pub use convert::{plot_from_kept, plot_to_keep};
pub use curves::{ADDED_MAX, Added, Curves, Lift, Which, table_name, unit_of};
pub use first::first_plot;
pub use keep::{KEPT_BYTES_MAX, NotAPlot, from_kept, to_keep};
pub use laid::{Arranged, Found, Laid, LaidCurve, LaidTable, Standing, arrange};
pub use level::{Level, Leveled};
pub use plan::{Edit, Plan};
