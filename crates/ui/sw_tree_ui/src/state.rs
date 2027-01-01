//! What the view keeps of each place of the tree it showed: an array's indices and the index chosen, the form of a
//! call, a write or a send, the last answer, a stream's watch. All of it is transient but [Settings].

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use sw_api::sw_api_types::{ApprovalId, Effects};
use sw_tree::{Path, Piece, Style, Watch};
use sw_tree_form::{Field, Form};

/// Most places the view keeps; past it, places without an answer or a watch are forgotten.
pub(crate) const PLACES_MAX: usize = 4_096;

/// How the view shows the elements of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Arrays {
    /// Every valid element at once, each trait folded.
    Unroll,
    /// One element at a time, with a selector of its index, each trait open.
    #[default]
    Stack,
}

/// How the view writes values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Values {
    /// As Rust expressions, quantities with their units: `Some(q!(120 Ω))`. A view saved with JSON, which is gone,
    /// opens with it.
    #[default]
    #[serde(alias = "Json")]
    Rust,
    /// In Rust's debug form, as the model holds them.
    Debug,
}

impl Values {
    /// The style of `sw_tree` it stands for.
    pub(crate) fn style(self) -> Style {
        match self {
            Self::Rust => Style::Rust,
            Self::Debug => Style::Debug,
        }
    }
}

/// The view's settings, saved with its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How arrays show.
    pub arrays: Arrays,
    /// How values are written.
    pub values: Values,
    /// The API's doc comments are hidden.
    pub hide_docs: bool,
}

/// What a request asked of a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    /// Called a method, or opened a stream function: its answer is of the return type.
    Call,
    /// Read a property: its answer is of the property's type.
    Read,
    /// Wrote a property: its answer is empty.
    Write,
    /// Sent an item to a sink: its answer is empty.
    Send,
}

impl Op {
    /// What it did, in words.
    pub(crate) fn done(self) -> &'static str {
        match self {
            Self::Call => "called",
            Self::Read => "read",
            Self::Write => "written",
            Self::Send => "sent",
        }
    }
}

/// Where a request stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// On its way.
    Waiting,
    /// The device answered these bytes.
    Bytes(Vec<u8>),
    /// The device refused the value of a write with an error of its API, these bytes.
    Refused(Vec<u8>),
    /// The gate, the slot or the device refused it, or it was not sent.
    Failed(String),
    /// On its way, held until the person answers the question under its row (DEV-27).
    Asking(Asked),
}

/// A call held until the person answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The approval that answers it.
    pub(crate) approval: ApprovalId,
    /// What the call counts as, the effects the question names.
    pub(crate) effects: Effects,
    /// Why it can only be cancelled: some of what it sends is not shown.
    pub(crate) cancel_only: Option<String>,
    /// Cancel took the focus once, so Enter cancels.
    pub(crate) focused: bool,
}

/// The last request of a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Last {
    pub(crate) op: Op,
    pub(crate) answer: Answer,
    /// Which request it is: an answer to an older one is dropped.
    pub(crate) ticket: u64,
}

impl Last {
    /// A request `op` that was not sent, for `why`.
    pub(crate) fn refused(op: Op, why: String) -> Self {
        // No request has ticket 0, so no answer takes its place.
        Self { op, answer: Answer::Failed(why), ticket: 0 }
    }
}

/// The valid indices of an array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Indices {
    /// Asked for.
    Asked,
    /// Read, ascending.
    Known(Vec<u32>),
    /// The device did not tell them.
    Failed(String),
}

/// What the view keeps of one place.
#[derive(Debug, Default)]
pub(crate) struct Place {
    /// An array's valid indices.
    pub(crate) indices: Option<Indices>,
    /// An array's element shown while arrays stack.
    pub(crate) current: Option<u32>,
    /// The arguments of a method or a stream function.
    pub(crate) form: Option<Result<Form, String>>,
    /// The value to write to a property or send to a sink.
    pub(crate) field: Option<Result<Field, String>>,
    pub(crate) last: Option<Last>,
    /// What the last request sent, as Rust: the arguments or the value, for its question.
    pub(crate) sent: String,
    /// A stream watched now or before.
    pub(crate) watch: Option<Watch>,
}

impl Place {
    /// Whether the person used it: a request was made or a stream watched.
    pub(crate) fn is_used(&self) -> bool {
        self.last.is_some() || self.watch.is_some()
    }
}

/// The places of the tree, by path.
#[derive(Debug, Default)]
pub(crate) struct Places {
    places: HashMap<Path, Place>,
    /// Why nothing can be asked of any place now: the module they belong to left its slot.
    gone: Option<&'static str>,
}

impl Places {
    /// The place at `path`, when the view kept one.
    pub(crate) fn get(&self, path: &Path) -> Option<&Place> {
        self.places.get(path)
    }

    /// The place at `path` to change, when the view kept one.
    pub(crate) fn get_mut(&mut self, path: &Path) -> Option<&mut Place> {
        self.places.get_mut(path)
    }

    /// The place at `path`, made when new.
    pub(crate) fn entry(&mut self, path: &Path) -> &mut Place {
        if self.places.len() >= PLACES_MAX && !self.places.contains_key(path) {
            self.places.retain(|_, place| place.is_used());
        }
        self.places.entry(path.clone()).or_default()
    }

    /// Every place with its path.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (&Path, &mut Place)> {
        self.places.iter_mut()
    }

    /// Forgets every place: the device or its API changed.
    pub(crate) fn clear(&mut self) {
        self.places.clear();
    }

    /// Asks nothing of any place from now on, for `why`; what the view kept of them stays.
    pub(crate) fn leave(&mut self, why: &'static str) {
        self.gone = Some(why);
    }

    /// What the places belong to is there again: they can be asked, and an array's indices not known yet are read anew.
    pub(crate) fn come_back(&mut self) {
        self.gone = None;
        for place in self.places.values_mut() {
            if !matches!(place.indices, Some(Indices::Known(_))) {
                place.indices = None;
            }
        }
    }

    /// Whether a request of any place waits for its answer.
    pub(crate) fn is_waiting(&self) -> bool {
        let mut last = self.places.values().filter_map(|place| place.last.as_ref());
        last.any(|last| matches!(last.answer, Answer::Waiting | Answer::Asking(_)))
    }

    /// Whether what the places belong to is gone.
    pub(crate) fn is_gone(&self) -> bool {
        self.gone.is_some()
    }

    /// The valid indices of the array at `path`, once read.
    pub(crate) fn indices(&self, path: &Path) -> Option<&[u32]> {
        match self.get(path)?.indices.as_ref()? {
            Indices::Known(valid) => Some(valid),
            Indices::Asked | Indices::Failed(_) => None,
        }
    }

    /// Whether a place inside `path`, and not `path` itself, was used: the jump list marks such an element.
    pub(crate) fn is_child_used(&self, path: &Path) -> bool {
        self.places.iter().any(|(at, place)| at.is_inside(path) && place.is_used())
    }

    /// Why no request can go to `path` now: its module left the slot, or an array index on its way is not read yet or is
    /// not valid.
    pub(crate) fn blocked(&self, path: &Path) -> Option<&'static str> {
        if self.gone.is_some() {
            return self.gone;
        }
        let mut outer = Path::root();
        for piece in path.pieces() {
            if let Piece::Index(index) = piece {
                match self.get(&outer).and_then(|place| place.indices.as_ref()) {
                    Some(Indices::Known(valid)) if valid.contains(index) => {}
                    Some(Indices::Known(_)) => return Some("The array has no element of this index."),
                    Some(Indices::Failed(_)) => return Some("The array's valid indices could not be read."),
                    Some(Indices::Asked) | None => return Some("The array's valid indices are being read."),
                }
            }
            outer = step(&outer, *piece);
        }
        None
    }
}

/// `path` one `piece` further.
fn step(path: &Path, piece: Piece) -> Path {
    match piece {
        Piece::Item(id) => path.item(id),
        Piece::Index(index) => path.index(index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_waits_for_the_indices_of_each_array_on_its_way() {
        let mut places = Places::default();
        let banks = Path::root().item(1);
        let enabled = banks.index(1).item(0);
        assert_eq!(places.blocked(&enabled), Some("The array's valid indices are being read."));
        places.entry(&banks).indices = Some(Indices::Known(vec![0, 2]));
        assert_eq!(places.blocked(&enabled), Some("The array has no element of this index."));
        places.entry(&banks).indices = Some(Indices::Known(vec![0, 1]));
        assert_eq!(places.blocked(&enabled), None);
        assert_eq!(places.blocked(&Path::root().item(3)), None, "no array on its way");
    }

    #[test]
    fn nothing_is_asked_of_a_module_that_left_its_slot() {
        let mut places = Places::default();
        let (gain, banks) = (Path::root().item(3), Path::root().item(1));
        places.entry(&gain).last = Some(Last { op: Op::Read, answer: Answer::Waiting, ticket: 1 });
        places.entry(&banks).indices = Some(Indices::Failed("gone".to_owned()));
        places.leave("It is gone.");
        assert_eq!(places.blocked(&gain), Some("It is gone."));
        assert!(places.get(&gain).is_some_and(Place::is_used), "what it answered stays");
        places.come_back();
        assert_eq!(places.blocked(&gain), None);
        assert_eq!(places.get(&banks).expect("kept").indices, None, "they are read anew");
    }

    #[test]
    fn an_element_is_used_once_a_place_inside_it_was() {
        let mut places = Places::default();
        let element = Path::root().item(1).index(0);
        places.entry(&element);
        assert!(!places.is_child_used(&element));
        places.entry(&element.item(0)).last = Some(Last { op: Op::Read, answer: Answer::Waiting, ticket: 0 });
        assert!(places.is_child_used(&element));
        assert!(!places.is_child_used(&Path::root().item(1).index(1)));
    }
}
