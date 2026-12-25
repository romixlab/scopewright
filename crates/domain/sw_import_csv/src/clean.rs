//! Names and units fit to be shown.

use std::collections::{HashMap, HashSet};

use crate::{ColumnChoice, NAME_BYTES_MAX, Role};

/// Room for a space and the digits of a number behind a name.
const NUMBER_BYTES_MAX: usize = 11;

/// Puts a space in the place of each character of the names and units that `misleads`, such as a control character.
///
/// The names stay unlike each other: one that is another's then gets a number. An error keeps the column it belongs to.
pub fn clean_names(columns: &mut [ColumnChoice], misleads: impl Fn(char) -> bool) {
    let is_clean = |text: &str| !text.contains(&misleads);
    let cleaned = |text: &str| text.replace(&misleads, " ").trim().to_owned();
    let mut taken: HashSet<String> = columns.iter().map(|c| c.name.clone()).filter(|name| is_clean(name)).collect();
    let mut numbers = HashMap::new();
    let mut renamed = HashMap::new();
    for column in columns.iter_mut() {
        if !is_clean(&column.unit) {
            column.unit = cleaned(&column.unit);
        }
        if !is_clean(&column.name) {
            let name = unlike(&cleaned(&column.name), &taken, &mut numbers);
            taken.insert(name.clone());
            renamed.insert(std::mem::replace(&mut column.name, name.clone()), name);
        }
    }
    for column in columns {
        if let Role::ErrorOf(of) = &mut column.role
            && let Some(name) = renamed.get(of.as_str())
        {
            of.clone_from(name);
        }
    }
}

/// `name`, or with the next number behind it where it is taken; `numbers` holds the last one of each name.
fn unlike(name: &str, taken: &HashSet<String>, numbers: &mut HashMap<String, u32>) -> String {
    let name = if name.is_empty() { "column" } else { name };
    if !taken.contains(name) {
        return name.to_owned();
    }
    let mut base = name.to_owned();
    base.truncate(base.floor_char_boundary(NAME_BYTES_MAX - NUMBER_BYTES_MAX));
    let last = numbers.entry(base.clone()).or_insert(1);
    // ends: a table has far fewer columns than there are numbers
    loop {
        *last += 1;
        let numbered = format!("{base} {last}");
        if !taken.contains(&numbered) {
            return numbered;
        }
    }
}
