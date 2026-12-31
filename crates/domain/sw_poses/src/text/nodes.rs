//! A KDL text taken apart word by word: each is asked for, and one nobody asked for is an error at its place.

use crate::short;
use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};
use sw_poses_api::{POSE_TEXT_MAX, POSE_WHY_MAX, PoseErrorOwned};
use ww_si::{Index, IndexFrom1};

/// Most blocks and block comments one text opens, in strings and comments too: a broken text may hide the start of a block from
/// a scan, and the parser takes up to 24 KiB of stack for each block in a block.
const BLOCKS_MAX: usize = 32;
/// Most of a word that an error repeats, in characters.
const TOLD_MAX: usize = 40;

/// What is wrong, and at which byte of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fault {
    at: usize,
    why: String,
}

impl Fault {
    /// `why`, at the byte `at` of the text.
    pub(super) fn at(at: usize, why: impl Into<String>) -> Self {
        Self { at, why: why.into() }
    }

    /// The error that tells the line and the column in `text`.
    pub(super) fn in_text(self, text: &str) -> PoseErrorOwned {
        let before = text.get(..text.floor_char_boundary(self.at)).unwrap_or(text);
        let line_start = before.rfind('\n').map_or(0, |end| end.saturating_add(1));
        let lines = before.matches('\n').count();
        let column = before.get(line_start..).unwrap_or_default().chars().count();
        PoseErrorOwned::BadText {
            line: number(lines),
            column: number(column),
            why: short::<POSE_WHY_MAX>(&self.why),
        }
    }
}

/// The number, 1 the first, of what `before` others come before.
fn number<Of>(before: usize) -> IndexFrom1<Of, u32> {
    // a text is far shorter than that
    let before = u32::try_from(before).unwrap_or(u32::MAX).min(u32::MAX - 1);
    IndexFrom1::from_index(Index::new(before)).expect("one below the last number")
}

/// Reads `text` as KDL.
pub(super) fn parse(text: &str) -> Result<KdlDocument, Fault> {
    if text.len() > POSE_TEXT_MAX {
        return Err(Fault { at: 0, why: "the text is longer than 64 KiB".to_owned() });
    }
    let opens = text.match_indices('{').map(|(at, _)| at).chain(text.match_indices("/*").map(|(at, _)| at));
    let mut opens: Vec<usize> = opens.collect();
    opens.sort_unstable();
    if let Some(at) = opens.get(BLOCKS_MAX) {
        return Err(Fault {
            at: *at,
            why: format!("the text has more than {BLOCKS_MAX} of {{ and /*"),
        });
    }
    KdlDocument::parse_v2(text).map_err(|error| {
        // the first is the one to fix: the others often follow from it
        let first = error.diagnostics.iter().min_by_key(|found| found.span.offset());
        Fault {
            at: first.map_or(0, |found| found.span.offset()),
            why: first.and_then(|found| found.message.clone()).unwrap_or_else(|| error.to_string()),
        }
    })
}

/// `word` as an error repeats it.
pub(super) fn told(word: &str) -> String {
    word.chars().take(TOLD_MAX).flat_map(char::escape_debug).collect()
}

/// One node, and which of its words were asked for.
pub(super) struct Words<'t> {
    node: &'t KdlNode,
    asked: Vec<&'static str>,
    arguments: usize,
}

impl<'t> Words<'t> {
    /// The words of `node`; a property that stands there twice is an error.
    pub(super) fn of(node: &'t KdlNode) -> Result<Self, Fault> {
        if let Some(ty) = node.ty() {
            return Err(Fault {
                at: start_of(node),
                why: format!("\"({})\" is no word here", told(ty.value())),
            });
        }
        let mut names: Vec<&str> = Vec::new();
        for name in node.entries().iter().filter_map(KdlEntry::name) {
            if names.contains(&name.value()) {
                return Err(Fault {
                    at: name.span().offset(),
                    why: format!("\"{}\" stands there twice", told(name.value())),
                });
            }
            names.push(name.value());
        }
        Ok(Self { node, asked: Vec::new(), arguments: 0 })
    }

    /// An error at the node.
    pub(super) fn fault(&self, why: impl Into<String>) -> Fault {
        Fault { at: start_of(self.node), why: why.into() }
    }

    /// The next argument.
    pub(super) fn argument(&mut self) -> Option<Word<'t>> {
        let entry = self.node.entries().iter().filter(|entry| entry.name().is_none()).nth(self.arguments)?;
        self.arguments = self.arguments.saturating_add(1);
        Some(Word { name: self.node.name().value(), entry })
    }

    /// The property `name`.
    pub(super) fn property(&mut self, name: &'static str) -> Option<Word<'t>> {
        self.asked.push(name);
        let entry = self.node.entries().iter().find(|entry| entry.name().is_some_and(|own| own.value() == name))?;
        Some(Word { name, entry })
    }

    /// The property `name`, which has to be there.
    pub(super) fn required(&mut self, name: &'static str) -> Result<Word<'t>, Fault> {
        self.property(name).ok_or_else(|| self.fault(format!("\"{name}=\" is missing")))
    }

    /// Fails for a word nobody asked for, and for a block where the node has none.
    pub(super) fn finish(self, has_block: bool) -> Result<(), Fault> {
        let mut arguments = 0_usize;
        for entry in self.node.entries() {
            let why = match entry.name() {
                Some(name) if self.asked.contains(&name.value()) => continue,
                Some(name) => format!("\"{}=\" is no word here; there are {}", told(name.value()), self.asked.join(", ")),
                None => {
                    arguments = arguments.saturating_add(1);
                    if arguments <= self.arguments {
                        continue;
                    }
                    format!("{} is one word too many", told(&entry.value().to_string()))
                }
            };
            return Err(Fault { at: start(entry), why });
        }
        match self.node.iter_children().next() {
            Some(child) if !has_block => Err(Fault {
                at: start_of(child),
                why: format!("\"{}\" has no block", told(self.node.name().value())),
            }),
            _ => Ok(()),
        }
    }
}

/// Where `node` starts.
pub(super) fn start_of(node: &KdlNode) -> usize {
    node.name().span().offset()
}

/// An error at `node` that says which names it may have.
pub(super) fn unknown(node: &KdlNode, known: &str) -> Fault {
    Fault {
        at: start_of(node),
        why: format!("\"{}\" is no word here; there are {known}", told(node.name().value())),
    }
}

fn start(entry: &KdlEntry) -> usize {
    entry.name().map_or_else(|| entry.span().offset(), |name| name.span().offset())
}

/// The value of an argument or a property.
#[derive(Clone, Copy)]
pub(super) struct Word<'t> {
    name: &'t str,
    entry: &'t KdlEntry,
}

impl<'t> Word<'t> {
    /// An error at the word.
    pub(super) fn fault(&self, why: impl Into<String>) -> Fault {
        Fault { at: start(self.entry), why: why.into() }
    }

    fn wants(&self, what: &str) -> Fault {
        self.fault(format!("\"{}\" takes {what}", told(self.name)))
    }

    /// The value, without a unit before it.
    fn plain(&self, what: &str) -> Result<&'t KdlValue, Fault> {
        match self.entry.ty() {
            Some(_) => Err(self.wants(what)),
            None => Ok(self.entry.value()),
        }
    }

    /// It as a text.
    pub(super) fn text(&self) -> Result<&'t str, Fault> {
        self.plain("a text")?.as_string().ok_or_else(|| self.wants("a text"))
    }

    /// It as a whole number.
    pub(super) fn whole<T: TryFrom<i128>>(&self) -> Result<T, Fault> {
        let what = "a whole number that is not too large";
        let whole = self.plain(what)?.as_integer().and_then(|whole| T::try_from(whole).ok());
        whole.ok_or_else(|| self.wants(what))
    }

    /// It as a number without a unit.
    pub(super) fn number(&self) -> Result<f64, Fault> {
        let what = "a number without a unit";
        self.plain(what)?;
        self.finite().ok_or_else(|| self.wants(what))
    }

    /// It as a number with the unit before it: `(deg)12.4`.
    pub(super) fn with_unit(&self) -> Result<(&'t str, f64), Fault> {
        let what = "a number with its unit before it, such as (deg)12.4";
        let unit = self.entry.ty().ok_or_else(|| self.wants(what))?;
        Ok((unit.value(), self.finite().ok_or_else(|| self.wants(what))?))
    }

    fn finite(&self) -> Option<f64> {
        let number = match self.entry.value() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "a number of more than 53 bits is read to the digits an f64 holds"
            )]
            KdlValue::Integer(whole) => *whole as f64,
            KdlValue::Float(number) => *number,
            KdlValue::String(_) | KdlValue::Bool(_) | KdlValue::Null => return None,
        };
        number.is_finite().then_some(number)
    }

    /// What it means of `words`.
    pub(super) fn one_of<T: Copy>(&self, words: &[(&str, T)]) -> Result<T, Fault> {
        let text = self.text()?;
        self.meaning(text, words)
    }

    /// What `text` of this word means of `words`.
    pub(super) fn meaning<T: Copy>(&self, text: &str, words: &[(&str, T)]) -> Result<T, Fault> {
        let found = words.iter().find(|(word, _)| *word == text).map(|(_, meaning)| *meaning);
        found.ok_or_else(|| {
            let known: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
            self.fault(format!("\"{}\" is not one of {}", told(text), known.join(", ")))
        })
    }
}
