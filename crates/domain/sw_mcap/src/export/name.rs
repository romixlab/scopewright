//! Names of any text as names that protobuf takes.

use std::collections::BTreeSet;

/// `name` with the letters, digits and `_` it has, and `_` for all others.
pub(super) fn identifier(name: &str) -> String {
    let mut made: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if made.is_empty() || made.starts_with(|c: char| c.is_ascii_digit()) {
        made.insert(0, '_');
    }
    made
}

/// `name`, or `name` with the first number behind it that none of `taken` has.
pub(super) fn unique(name: String, taken: &mut BTreeSet<String>) -> String {
    let mut made = name.clone();
    let mut number = 2_u32;
    while !taken.insert(made.clone()) {
        made = format!("{name}_{number}");
        number += 1;
    }
    made
}

#[cfg(test)]
mod tests {
    use super::{identifier, unique};
    use std::collections::BTreeSet;

    #[test]
    fn names_are_what_protobuf_takes_and_differ() {
        let mut taken = BTreeSet::new();
        let names = ["Supply (V)", "Supply [V]", "1 µs", ""].map(|name| unique(identifier(name), &mut taken));
        assert_eq!(names, ["Supply__V_", "Supply__V__2", "_1__s", "_"]);
    }
}
