//! A look (SCR-12): a script that says how the items of a track are shown.
//!
//! It gets items as values, from [items::shown](crate::items::shown) for the types the app knows, and gives what eventfull's
//! contract for showing items asks for: a label, a colour of the theme by its name, a row, a value, the rows of a card. It has
//! no commands, and keeps nothing between two calls, so its answers are kept by who asks.

use crate::language::Fault;
use crate::value::Value;
use eventfull_show_api::{ShownBatchOwned, SummaryOwned};
use ww_si::Count;
use ww_si::units::Item;

/// A look, compiled.
pub trait Look: Send {
    /// How `items` are shown, one answer for each. What it says is cut to the limits of the contract, and is not trusted beyond
    /// that.
    ///
    /// # Errors
    ///
    /// What the first item met that the script failed at. No item of this call has an answer then.
    fn show(&mut self, items: Vec<Value>) -> Result<ShownBatchOwned, Fault>;

    /// What the card of a group says of its `count` items together; `first` are the first ones. Empty for a look without a
    /// word for groups.
    ///
    /// # Errors
    ///
    /// What the script failed at.
    fn summary(&mut self, first: Vec<Value>, count: Count<Item, u64>) -> Result<SummaryOwned, Fault>;
}
