//! Which name a script may have (SCR-1): its path below `scripts/`, where a `/` makes a folder.
//!
//! A new name is taken or refused, never mended. A script of an older version had any name, so the one it gets is mended here.

use std::collections::BTreeSet;
use sw_data::names::{self, NameError};
use sw_script::store::Name;
use sw_script_api::SCRIPT_NAME_MAX;
use ww_api::prelude::MaxLen;

/// Why a script gets no blank name.
const BLANK_NAME: &str = "a script's name is not blank";

/// What a script is called whose old name leaves nothing to call it by.
const NAMELESS: &str = "script";

/// Refuses `name` when a path cannot have it, saying why.
pub(super) fn check(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err(BLANK_NAME.to_owned());
    }
    name.split('/').try_for_each(|part| names::check(part).map(drop)).map_err(|why| why.to_string())
}

/// `name` with `end` after it, its own end cut where both are too long.
pub(super) fn with_end(name: &str, end: &str) -> Name {
    let mut room = SCRIPT_NAME_MAX.saturating_sub(end.len()).min(name.len());
    while !name.is_char_boundary(room) {
        room -= 1;
    }
    MaxLen::new(format!("{}{end}", &name[..room])).expect("the name was cut to its room")
}

/// The name that a script of an older version called `old` gets: the same where a path can have it and it is not among
/// `taken`, which it is added to.
pub(super) fn of_old(old: &str, taken: &mut BTreeSet<String>) -> Name {
    let mended = mended(old);
    let mut number = 1_u32;
    loop {
        let end = if number == 1 { String::new() } else { format!(" {number}") };
        let name = with_end(&mended, &end);
        if taken.insert(name.to_string()) {
            return name;
        }
        number = number.saturating_add(1);
    }
}

/// `old` with what no part of a path has replaced or left out.
fn mended(old: &str) -> String {
    let mut name = old.to_owned();
    // each turn takes away what it was refused for, so it ends
    while let Err(why) = names::check(&name) {
        name = match why {
            NameError::Separator(c) => name.replace(c, "-"),
            NameError::Unseen(c) => name.replace(c, ""),
            NameError::End => name.trim_end_matches(['.', ' ']).to_owned(),
            NameError::Device => with_end(&format!("{NAMELESS} {name}"), "").trim_end_matches(['.', ' ']).to_owned(),
            NameError::Empty | NameError::Folder | NameError::TooLong => NAMELESS.to_owned(),
        };
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_path_that_leads_nowhere_else() {
        for good in ["sweep", "bench/sweep 85 °C", "ä"] {
            assert_eq!(check(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            " ",
            "/a",
            "a/",
            "a//b",
            "../a",
            "a\\b",
            "a:b",
            "NUL",
            "a\u{202e}b",
            "a.",
            "a\nb",
        ] {
            assert!(check(bad).is_err(), "{bad:?} is refused");
        }
    }

    #[test]
    fn an_old_name_stays_where_it_can_and_is_never_there_twice() {
        let mut taken = BTreeSet::from(["sweep".to_owned()]);
        let mut named = |old: &str| of_old(old, &mut taken).to_string();
        assert_eq!(named("power, 5 V"), "power, 5 V");
        assert_eq!([named("sweep"), named("sweep")], ["sweep 2", "sweep 3"]);
        assert_eq!(
            [named("I2C: a/b"), named("NUL"), named(" "), named("..")],
            ["I2C- a-b", "script NUL", "script", "script 2"]
        );
        for long in ["ä".repeat(SCRIPT_NAME_MAX / 2), format!("nul.{}", "x".repeat(SCRIPT_NAME_MAX - 4))] {
            for name in [named(&long), named(&long)] {
                assert!(name.len() <= SCRIPT_NAME_MAX && check(&name).is_ok(), "{name:?}");
            }
        }
    }
}
