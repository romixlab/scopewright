//! What a value of a script may hold: the paths of the API it may stand for.

use std::collections::BTreeSet;
use sw_api_types::PATH_MAX;

/// Most paths one value is followed with; one with more counts as unknown.
const PATHS_MAX: usize = 32;
/// Longest path followed, in bytes: longer than any a report shows.
const LENGTH_MAX: usize = 2 * PATH_MAX;

/// What a value may be. It only grows while a text is looked at, so a look at the text again and again ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    /// The paths it may be itself.
    pub direct: BTreeSet<String>,
    /// The paths it may hold in a list or a map, at any depth.
    pub inside: BTreeSet<String>,
    /// Whether it may be, or hold, any path.
    pub is_unknown: bool,
    /// Whether it may be a text, which may name a function.
    pub is_text: bool,
    /// Whether it may hold a text.
    pub has_text: bool,
    /// Whether it may be, or hold, a stream the text opened.
    pub is_stream: bool,
    /// Whether it may be, or hold, what gives one block after the other: `noise(..)`, whose `next` is no wait.
    pub is_blocks: bool,
    /// Whether it may be, or hold, a function: `value.name(..)` may then call the one a map has as `name`.
    pub is_function: bool,
}

impl Held {
    /// A value nothing is known of.
    pub fn unknown() -> Self {
        Self {
            is_unknown: true,
            is_text: true,
            has_text: true,
            is_stream: true,
            is_blocks: true,
            is_function: true,
            ..Self::default()
        }
    }

    /// A function.
    pub fn function() -> Self {
        Self { is_function: true, ..Self::default() }
    }

    /// What gives one block after the other.
    pub fn blocks() -> Self {
        Self { is_blocks: true, ..Self::default() }
    }

    /// A value that is a text, or anything else that holds no path.
    pub fn text() -> Self {
        Self { is_text: true, ..Self::default() }
    }

    /// The path `path`.
    pub fn node(path: String) -> Self {
        if path.len() > LENGTH_MAX {
            return Self::unknown();
        }
        Self { direct: BTreeSet::from([path]), ..Self::default() }
    }

    /// Adds what `other` may be. Gives whether that is new.
    pub fn add(&mut self, other: &Self) -> bool {
        let before = self.size();
        self.is_unknown |= other.is_unknown;
        self.is_text |= other.is_text;
        self.has_text |= other.has_text;
        self.is_stream |= other.is_stream;
        self.is_blocks |= other.is_blocks;
        self.is_function |= other.is_function;
        // an unknown value with paths keeps them: they are named in the list as well
        for (own, new) in [(&mut self.direct, &other.direct), (&mut self.inside, &other.inside)] {
            for path in new {
                if own.len() < PATHS_MAX {
                    own.insert(path.clone());
                } else if !own.contains(path) {
                    self.is_unknown = true;
                }
            }
        }
        self.size() != before
    }

    fn size(&self) -> (usize, usize, [bool; 6]) {
        let flags = [
            self.is_unknown,
            self.is_text,
            self.has_text,
            self.is_stream,
            self.is_blocks,
            self.is_function,
        ];
        (self.direct.len(), self.inside.len(), flags)
    }

    /// This, or what `other` may be.
    #[must_use]
    pub fn or(mut self, other: &Self) -> Self {
        self.add(other);
        self
    }

    /// A list or a map that holds this.
    #[must_use]
    pub fn contained(&self) -> Self {
        let inside = Self { inside: self.direct.clone(), ..Self::default() };
        let mut held = inside.or(&Self { inside: self.inside.clone(), ..Self::default() });
        held.is_unknown |= self.is_unknown;
        held.is_stream |= self.is_stream;
        held.is_blocks |= self.is_blocks;
        held.is_function |= self.is_function;
        held.has_text = self.is_text || self.has_text;
        held
    }

    /// What an element of this may be: one of a list in a list as well.
    #[must_use]
    pub fn elements(&self) -> Self {
        Self {
            direct: self.inside.clone(),
            inside: self.inside.clone(),
            is_unknown: self.is_unknown,
            is_text: self.has_text,
            has_text: self.has_text,
            is_stream: self.is_stream,
            is_blocks: self.is_blocks,
            is_function: self.is_function,
        }
    }

    /// What a function may give back that got this: the value, a part of it, or one that holds it.
    #[must_use]
    pub fn mixed(&self) -> Self {
        self.clone().or(&self.contained()).or(&self.elements())
    }

    /// Whether this is a stream and nothing else: what a command answers counts as a text.
    pub fn is_only_stream(&self) -> bool {
        self.is_stream && !self.is_unknown && !self.is_text && self.direct.is_empty()
    }

    /// Whether this gives one block after the other and is nothing else.
    pub fn is_only_blocks(&self) -> bool {
        self.is_blocks && !self.is_stream && !self.is_unknown && !self.is_text && self.direct.is_empty()
    }

    /// Whether a function that gets this, or a part of it, may get a path.
    pub fn may_be_path(&self) -> bool {
        self.is_unknown || !self.direct.is_empty() || !self.inside.is_empty()
    }

    /// Whether this is a path and nothing else: no list or map with one, and nothing unknown.
    pub fn is_only_paths(&self) -> bool {
        !self.direct.is_empty() && !self.is_unknown && self.inside.is_empty()
    }

    /// Whether this holds what a list or a map keeps from the look: a path or a function. No command takes one.
    pub fn is_no_value(&self) -> bool {
        self.may_be_path() || self.is_function
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_of_a_list_is_what_was_put_in() {
        let list = Held::node("a.b".to_owned()).contained();
        assert!(list.direct.is_empty(), "the list is no path itself");
        assert_eq!(list.elements().direct, BTreeSet::from(["a.b".to_owned()]));
    }

    #[test]
    fn a_function_is_seen_in_a_list_and_out_of_it() {
        let list = Held::function().contained();
        assert!(list.is_function && list.elements().is_function, "{list:?}");
        assert!(Held::text().add(&Held::function()), "it is new, so the text is looked at again");
    }

    #[test]
    fn too_many_paths_make_a_value_unknown() {
        let mut held = Held::default();
        for number in 0..=PATHS_MAX {
            held.add(&Held::node(format!("a[{number}]")));
        }
        assert!(held.is_unknown, "one path does not fit");
        assert!(!held.add(&Held::node("b".to_owned())), "nothing more is new, so a look at the text ends");
    }

    #[test]
    fn a_path_that_is_too_long_is_unknown() {
        assert!(Held::node("a".repeat(LENGTH_MAX + 1)).is_unknown);
    }
}
