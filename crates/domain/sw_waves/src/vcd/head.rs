//! The definitions of a file: from its start to `$enddefinitions`.

use super::words::{Word, Words};
use crate::scopes::{NAME_MAX, Scopes};
use crate::signals::{Defined, Signals, count};
use crate::time::Step;
use core::fmt;
use eventfull_reader_module::module_api::misleads;
use std::collections::BTreeSet;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most words of a command that are kept: a definition has a kind, a width, a code and a name of a word or a few.
const PARTS_MAX: usize = 8;

/// Why the definitions do not read. Each is a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadError {
    /// The file ends before they do.
    Cut,
    /// The unit of time is none that is known.
    Step(String),
}

impl fmt::Display for HeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cut => f.write_str("The file ends before its definitions do, so it holds no changes."),
            Self::Step(said) => write!(f, "The file counts its times in {said:?}, which is no unit of time."),
        }
    }
}

impl core::error::Error for HeadError {}

/// A command that is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Step,
    Scope,
    Leave,
    Signal,
    End,
    /// A date, a comment, or one that is not known.
    Other,
}

/// Reads the definitions.
#[derive(Debug)]
pub struct Head {
    words: Words,
    command: Option<Command>,
    /// The words of the command, the first [PARTS_MAX].
    parts: Vec<Vec<u8>>,
    step: Option<Step>,
    signals: Signals,
    /// Words that stand in no command, and scopes left that were not entered.
    damaged: Count<Item, u64>,
    is_done: bool,
}

impl Head {
    /// Begins at the start of a file, of which the scopes at the paths `picks` are taken in; all without a pick.
    pub fn new(picks: BTreeSet<String>) -> Self {
        Self {
            words: Words::default(),
            command: None,
            parts: Vec::new(),
            step: None,
            signals: Signals::new(Scopes::new(picks)),
            damaged: Count::new(0),
            is_done: false,
        }
    }

    /// Reads the next `piece` of the file, the last one where `is_last`. Whether the definitions are whole; then it takes no
    /// more.
    ///
    /// # Errors
    ///
    /// [HeadError] where the definitions do not read to their end.
    pub fn feed(&mut self, piece: Vec<u8>, is_last: bool) -> Result<bool, HeadError> {
        self.words.feed(piece, is_last);
        while !self.is_done {
            let Some(word) = self.words.next() else {
                return if is_last { Err(HeadError::Cut) } else { Ok(false) };
            };
            match (self.command, command(word.bytes)) {
                (Some(ended), _) if word.bytes == b"$end" => {
                    self.command = None;
                    let parts = core::mem::take(&mut self.parts);
                    self.end(ended, &parts)?;
                }
                (Some(_), _) => keep(&mut self.parts, &word),
                (None, Some(begun)) => self.command = Some(begun),
                (None, None) => count(&mut self.damaged),
            }
        }
        Ok(true)
    }

    /// Does what the `command` with the words `parts` says.
    fn end(&mut self, command: Command, parts: &[Vec<u8>]) -> Result<(), HeadError> {
        match command {
            Command::Step => {
                let said = parts.iter().map(|part| text(part)).collect::<Vec<_>>().join(" ");
                self.step = Some(Step::of(&said).ok_or(HeadError::Step(said))?);
            }
            Command::Scope => {
                let (kind, own) = parts.split_first().map_or((String::new(), parts), |(kind, own)| (text(kind), own));
                self.signals.scopes.enter(&kind, &name(own));
            }
            Command::Leave => {
                if !self.signals.scopes.leave() {
                    count(&mut self.damaged);
                }
            }
            Command::Signal => {
                let [kind, width, code, own @ ..] = parts else {
                    count(&mut self.damaged);
                    return Ok(());
                };
                let (kind, width, name) = (text(kind), text(width), name(own));
                self.signals.define(Defined { kind: &kind, type_name: &kind, width: &width, code, name: &name });
            }
            Command::End => {
                self.signals.settle(self.step.unwrap_or_default());
                self.is_done = true;
            }
            Command::Other => {}
        }
        Ok(())
    }

    /// Where the changes begin.
    pub fn at(&self) -> Bytes<u64> {
        self.words.at()
    }

    /// The step of its times; `None` where the file says none.
    pub fn step(&self) -> Option<Step> {
        self.step
    }

    /// Words that belong to nothing.
    pub fn damaged(&self) -> Count<Item, u64> {
        self.damaged
    }

    /// Its signals.
    pub fn signals(&self) -> &Signals {
        &self.signals
    }

    /// Its signals, to read their changes.
    pub fn into_signals(self) -> Signals {
        self.signals
    }
}

/// The command that `word` begins; `None` for a word that begins none.
fn command(word: &[u8]) -> Option<Command> {
    Some(match word {
        b"$timescale" => Command::Step,
        b"$scope" => Command::Scope,
        b"$upscope" => Command::Leave,
        b"$var" => Command::Signal,
        b"$enddefinitions" => Command::End,
        // an end of nothing
        b"$end" => return None,
        [b'$', ..] => Command::Other,
        _ => return None,
    })
}

/// Adds `word` to the `parts` of a command, cut to the longest name.
fn keep(parts: &mut Vec<Vec<u8>>, word: &Word<'_>) {
    if parts.len() < PARTS_MAX {
        parts.push(word.bytes.get(..NAME_MAX).unwrap_or(word.bytes).to_vec());
    }
}

/// The text of a word, without letters that no name may have: those that draw nothing or turn what stands beside them.
fn text(part: &[u8]) -> String {
    let shown = |letter: char| if misleads(letter) { '\u{fffd}' } else { letter };
    String::from_utf8_lossy(part).chars().map(shown).collect()
}

/// The name that `parts` write: `data [7:0]` is `data[7:0]`, and `\a+b` of Verilog is `a+b`.
fn name(parts: &[Vec<u8>]) -> String {
    let mut name = String::new();
    for part in parts {
        let part = text(part);
        if !name.is_empty() && !part.starts_with('[') {
            name.push(' ');
        }
        name.push_str(&part);
    }
    let name = name.strip_prefix('\\').unwrap_or(&name);
    let name = name.get(..name.floor_char_boundary(NAME_MAX)).unwrap_or(name);
    if name.is_empty() { "unnamed".to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::{Head, HeadError};
    use crate::vcd::{Kind, Step};
    use std::collections::BTreeSet;

    fn read(text: &str) -> Result<(bool, Head), HeadError> {
        let mut head = Head::new(BTreeSet::new());
        let is_done = head.feed(text.as_bytes().to_vec(), true)?;
        Ok((is_done, head))
    }

    #[test]
    fn definitions_give_signals_with_their_scopes() {
        let text = "$date today $end $version a b c d e f g h i j k $end $timescale 10 ps $end\n\
                    $scope module top $end $var wire 8 ! data [7:0] $end $var real 64 \" \\t+u $end\n\
                    $scope task t $end $var string 1 # said $end $var event 1 $ go $end $upscope $end $upscope $end\n\
                    $enddefinitions $end\n#0";
        let (is_done, head) = read(text).expect("it reads");
        assert!(is_done);
        let labels: Vec<_> = head.signals().taken().iter().map(|signal| signal.label.as_str()).collect();
        assert_eq!(labels, ["top.data[7:0]", "top.t+u", "top.t.said", "top.t.go"]);
        assert_eq!(head.signals().taken()[2].kind, Kind::Text);
        assert_eq!(head.signals().taken()[3].kind, Kind::Event);
        assert_eq!((head.step(), head.damaged().get()), (Step::of("10ps"), 0));
        assert_eq!(head.at().get(), text.find("\n#0").expect("the end") as u64);
    }

    #[test]
    fn a_letter_that_draws_nothing_is_no_part_of_a_name() {
        let (_, head) = read("$var wire 1 ! a\u{202e}b $end $enddefinitions $end ").expect("it reads");
        assert_eq!(head.signals().taken()[0].label, "a\u{fffd}b");
    }

    #[test]
    fn a_step_behind_the_signals_counts_as_well() {
        let wide = |step: &str| {
            let text = format!("$var wire 5000 ! s $end $timescale {step} $end $enddefinitions $end ");
            read(&text).expect("it reads").1.signals().taken().len()
        };
        assert_eq!((wide("1 ns"), wide("1 ps")), (1, 0), "a value between two nanoseconds has fewer bits");
    }

    #[test]
    fn what_does_not_read_says_why() {
        assert_eq!(read("$scope module top $end").err(), Some(HeadError::Cut));
        assert_eq!(read("").err(), Some(HeadError::Cut));
        let step = read("$timescale 1 week $end $enddefinitions $end").err();
        assert!(step.is_some_and(|error| error.to_string().contains("\"1 week\"")));
        let (_, head) = read("stray $upscope $end $var wire 1 $end $enddefinitions $end ").expect("it reads");
        assert_eq!((head.damaged().get(), head.step()), (3, None));
    }
}
