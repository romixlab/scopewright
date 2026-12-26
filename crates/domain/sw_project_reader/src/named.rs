//! Things found by name: one, none, or several, which is told and never guessed.

/// Most names an error lists.
const LISTED_MAX: usize = 20;

/// A name that leads to nothing, or to several things.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// What was looked for: `run`, `track`.
    pub what: &'static str,
    /// The name asked for.
    pub name: String,
    /// How many have it.
    pub count: usize,
    /// Those that have it, each told apart; where none has, the names there are. At most a few.
    pub others: Vec<String>,
}

impl core::fmt::Display for Named {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self { what, name, count, others } = self;
        let others = others.join(", ");
        match count {
            0 if others.is_empty() => write!(f, "no {what} is named {name:?}: there is none"),
            0 => write!(f, "no {what} is named {name:?}: there are {others}"),
            _ => write!(f, "{count} {what}s are named {name:?}: {others}"),
        }
    }
}

impl core::error::Error for Named {}

/// The only one of `all` whose `name_of` is `name`.
///
/// # Errors
///
/// [Named] when none or several have it: then `told` tells them apart.
pub(crate) fn only<T>(
    (what, name): (&'static str, &str),
    all: Vec<T>,
    name_of: impl Fn(&T) -> &str,
    told: impl Fn(&T) -> String,
) -> Result<T, Named> {
    let (mut found, rest): (Vec<T>, Vec<T>) = all.into_iter().partition(|one| name_of(one) == name);
    let others = match found.len() {
        1 => return Ok(found.remove(0)),
        0 => rest.iter().take(LISTED_MAX).map(|one| format!("{:?}", name_of(one))).collect(),
        _ => found.iter().take(LISTED_MAX).map(told).collect(),
    };
    Err(Named { what, name: name.to_owned(), count: found.len(), others })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(name: &str) -> Result<(usize, &'static str), Named> {
        let all = vec![(0, "adc"), (1, "bus"), (2, "bus")];
        only(("track", name), all, |(_, name)| name, |(at, _)| format!("tracks[{at}]"))
    }

    #[test]
    fn a_name_leads_to_one_thing_or_tells_why_not() {
        assert_eq!(find("adc"), Ok((0, "adc")));
        let twice = find("bus").expect_err("two have it");
        assert_eq!(twice.to_string(), r#"2 tracks are named "bus": tracks[1], tracks[2]"#);
        let none = find("spi").expect_err("none has it");
        assert_eq!(
            (none.count, none.to_string()),
            (0, r#"no track is named "spi": there are "adc", "bus", "bus""#.to_owned())
        );
    }
}
