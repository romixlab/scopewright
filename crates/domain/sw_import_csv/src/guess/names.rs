//! What the columns are called and measured in.

use std::collections::{HashMap, HashSet};

use crate::split::Record;
use crate::{NAME_BYTES_MAX, UNIT_BYTES_MAX};

/// The name of a column.
pub(super) struct Named {
    /// As the head has it, without the unit; empty where the file gives none
    pub(super) head: String,
    /// The same, but unique, and `column 3` where the file gives none
    pub(super) name: String,
    pub(super) unit: String,
}

/// Whether a line under the head is one of units: short, and none with a space in it.
pub(super) fn are_units(record: &Record) -> bool {
    record.cells.iter().all(|c| c.chars().count() <= 12 && !c.trim().contains(' '))
}

/// The name and the unit of each of `width` columns.
pub(super) fn names_of(head: Option<&Record>, units: Option<&Record>, width: usize) -> Vec<Named> {
    let cell = |record: Option<&'_ Record>, at: usize| record.and_then(|r| r.cells.get(at)).map_or("", |c| c.trim()).to_owned();
    let mut unique = Unique::default();
    let named = (0..width).map(|at| {
        let (mut head, mut unit) = split_unit(&cell(head, at));
        if units.is_some() {
            // `( )` names no unit: one of spaces is refused further on
            unit = cell(units, at).trim_matches(['(', ')', '[', ']']).trim().to_owned();
        }
        // room for a number behind it
        head.truncate(head.floor_char_boundary(NAME_BYTES_MAX - 8));
        head.truncate(head.trim_end().len());
        let name = if head.is_empty() {
            format!("column {}", at + 1)
        } else {
            head.clone()
        };
        Named { head, name: unique.name(&name), unit }
    });
    named.collect()
}

/// `Vin (V)` and `Vin [V]` as the name and the unit.
fn split_unit(head: &str) -> (String, String) {
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((name, unit)) = head.strip_suffix(close).and_then(|h| h.rsplit_once(open))
            && !name.trim().is_empty()
            && unit.len() <= UNIT_BYTES_MAX
        {
            return (name.trim().to_owned(), unit.trim().to_owned());
        }
    }
    (head.to_owned(), String::new())
}

/// Gives each name once: `Vout`, then `Vout 2`.
#[derive(Default)]
struct Unique {
    taken: HashSet<String>,
    /// How often a name was asked for, so thousands of one name are not tried from the first again
    asked: HashMap<String, u32>,
}

impl Unique {
    fn name(&mut self, name: &str) -> String {
        let asked = self.asked.entry(name.to_owned()).or_default();
        let mut free = name.to_owned();
        loop {
            *asked += 1;
            if *asked > 1 {
                free = format!("{name} {asked}");
            }
            if self.taken.insert(free.clone()) {
                return free;
            }
        }
    }
}
