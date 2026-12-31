//! What the statements of a DBC file say of its messages and signals: names of values, comments, cycle times, floats and
//! the selectors of multiplexed signals.

use crate::identifier::{id_of, is_no_message};
use crate::model::{LABELS_MAX, Message, NumberKind, RANGES_MAX, Selection, Signal};
use crate::problem::{Fault, Missing, Problems, SignalFault};
use crate::text::name_of;
use crate::token::{Kind, Tokens, is_keyword};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;
use ww_can_bus::CanId;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// The named numbers of a table.
pub(crate) type Table<'t> = Vec<(i64, &'t str)>;
/// The tables of values of a file by their names.
pub(crate) type Tables<'t> = BTreeMap<&'t str, Table<'t>>;

/// Most named values that the signals of a file have from tables, all together: a short file can name one long table
/// again and again.
const COPIED_MAX: Count<Item, u32> = Count::new(500_000);

/// The attribute of a message that holds the time from one frame to the next, in milliseconds.
const CYCLE: &str = "GenMsgCycleTime";

const MESSAGE_ID: &str = "the identifier of a message";
const SIGNAL_NAME: &str = "the name of a signal";

/// A file being read for the second time, its messages and signals known.
pub(crate) struct Details<'t, 'd> {
    tokens: Tokens<'t>,
    messages: &'d mut BTreeMap<CanId, Message>,
    tables: &'d Tables<'t>,
    /// How many named values came from tables so far.
    copied: Count<Item, u32>,
    /// The messages with a statement about their cycle time.
    cycles_told: BTreeSet<CanId>,
    /// The cycle time of the others.
    default_cycle: Option<Millis<u32>>,
}

impl<'t, 'd> Details<'t, 'd> {
    /// The file of `tokens`, from its start, with its `messages` and `tables`.
    pub(crate) fn new(tokens: Tokens<'t>, messages: &'d mut BTreeMap<CanId, Message>, tables: &'d Tables<'t>) -> Self {
        Self {
            tokens,
            messages,
            tables,
            copied: Count::new(0),
            cycles_told: BTreeSet::new(),
            default_cycle: None,
        }
    }

    /// Reads every statement about a message or a signal into it; what is wrong with one is told.
    pub(crate) fn read(mut self) -> Problems {
        let mut problems = Problems::default();
        while let Some(token) = self.tokens.next() {
            if let Err(fault) = self.statement(token.kind) {
                problems.tell(token.line, fault);
            }
            self.tokens.pass_statement();
        }
        for (id, message) in self.messages {
            if !self.cycles_told.contains(id) {
                message.cycle = self.default_cycle;
            }
        }
        problems
    }

    /// Reads the statement that starts with `word`, unless it is about nothing here.
    fn statement(&mut self, word: Kind<'_>) -> Result<(), Fault> {
        match word {
            Kind::Word("VAL_") => self.labels(),
            Kind::Word("SG_MUL_VAL_") => self.selection(),
            Kind::Word("SIG_VALTYPE_") => self.float(),
            Kind::Word("CM_") => self.comment(),
            Kind::Word("BA_") => self.attribute(),
            Kind::Word("BA_DEF_DEF_") => self.default_of_attribute(),
            Kind::Word("NS_") => {
                self.tokens.pass_names();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// `VAL_ 2364540158 Gear 0 "Neutral" 1 "First" ;`, or `VAL_ 2364540158 Gear Gears ;` with the name of a table. The
    /// values of a variable of the environment are passed over.
    fn labels(&mut self) -> Result<(), Fault> {
        let Ok(number) = self.tokens.word(MESSAGE_ID)?.parse::<u32>() else {
            return Ok(());
        };
        let Some((_, message)) = message_of(self.messages, number)? else {
            return Ok(());
        };
        let signal = signal_of(message, self.tokens.word(SIGNAL_NAME)?)?;
        if let Some(name) = self.tokens.peek().and_then(|token| table_name(token.kind)) {
            let table = self.tables.get(name).ok_or_else(|| Fault::Unknown(Missing::Table(name_of(name))))?;
            self.copied = copy_table(table, signal, self.copied)?;
            return Ok(());
        }
        read_labels(&mut self.tokens, signal)
    }

    /// `SG_MUL_VAL_ 2364540158 Pressure Page 3-3, 5-7 ;`: the selector of a signal, and its values that pick it.
    fn selection(&mut self) -> Result<(), Fault> {
        let Some((_, message)) = message_at(&mut self.tokens, self.messages)? else {
            return Ok(());
        };
        let name = self.tokens.word(SIGNAL_NAME)?;
        let selector = name_of(self.tokens.word("the name of a selector")?);
        let values = ranges(&mut self.tokens)?;
        pick(message, name, selector, values)
    }

    /// `SIG_VALTYPE_ 2364540158 Pressure : 1;`: 0 is a whole number, 1 a float of 32 bits, 2 one of 64.
    fn float(&mut self) -> Result<(), Fault> {
        let Some(signal) = signal_at(&mut self.tokens, self.messages)? else {
            return Ok(());
        };
        // the format's description has no colon, most files do
        if self.tokens.peek().is_some_and(|token| token.kind == Kind::Mark(':')) {
            self.tokens.mark(':', "a colon")?;
        }
        let code: u8 = self.tokens.number("0, 1 or 2")?;
        set_float(signal, code)
    }

    /// `CM_ BO_ 2364540158 "Sent while the engine runs." ;`, or with `SG_` and the name of a signal. A comment on the file,
    /// a node or a variable is passed over.
    fn comment(&mut self) -> Result<(), Fault> {
        if let Some(Kind::Text(_) | Kind::OpenText) = self.tokens.peek().map(|token| token.kind) {
            self.tokens.text()?;
            return Ok(());
        }
        let about = self.tokens.word("a text in quotes, or what it is about")?;
        if about == "SG_" && names_no_signal(self.tokens) {
            return self.unnamed_comment();
        }
        if let Some(comment) = comment_place(about, &mut self.tokens, self.messages)? {
            *comment = comment_of(self.tokens.text()?);
        }
        Ok(())
    }

    /// `CM_ SG_ 2364540158 "Sent while the engine runs." ;`: the message has what is said of a signal without a name, unless it
    /// has a comment already.
    fn unnamed_comment(&mut self) -> Result<(), Fault> {
        let Some((_, message)) = message_at(&mut self.tokens, self.messages)? else {
            return Ok(());
        };
        let text = self.tokens.text()?;
        if message.comment.is_empty() {
            message.comment = comment_of(text);
        }
        Err(Fault::UnnamedComment)
    }

    /// `BA_ "GenMsgCycleTime" BO_ 2364540158 100;`. Of other attributes only the message or signal is checked.
    fn attribute(&mut self) -> Result<(), Fault> {
        const VALUE: &str = "the value of an attribute";
        let name = self.tokens.text()?;
        match self.tokens.peek().map(|token| token.kind) {
            Some(Kind::Word("BO_")) => {
                self.tokens.word(VALUE)?;
                self.attribute_of_message(name)
            }
            Some(Kind::Word("SG_")) => {
                self.tokens.word(VALUE)?;
                signal_at(&mut self.tokens, self.messages)?;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The attribute `name` of the message whose identifier comes next.
    fn attribute_of_message(&mut self, name: &str) -> Result<(), Fault> {
        let Some((id, message)) = message_at(&mut self.tokens, self.messages)? else {
            return Ok(());
        };
        if name == CYCLE {
            // one that does not read is not the default either
            self.cycles_told.insert(id);
            message.cycle = cycle(&mut self.tokens)?;
        }
        Ok(())
    }

    /// `BA_DEF_DEF_ "GenMsgCycleTime" 0;`: what holds where no `BA_` says otherwise.
    fn default_of_attribute(&mut self) -> Result<(), Fault> {
        if self.tokens.text()? == CYCLE {
            self.default_cycle = cycle(&mut self.tokens)?;
        }
        Ok(())
    }
}

/// The message that the file numbers `number`; `None` for the one that holds the signals of no message.
fn message_of(messages: &mut BTreeMap<CanId, Message>, number: u32) -> Result<Option<(CanId, &mut Message)>, Fault> {
    if is_no_message(number) {
        return Ok(None);
    }
    let id = id_of(number)?;
    let message = messages.get_mut(&id).ok_or(Fault::Unknown(Missing::Message(number)))?;
    Ok(Some((id, message)))
}

/// The message whose identifier comes next, as [message_of] has it.
fn message_at<'m>(tokens: &mut Tokens<'_>, messages: &'m mut BTreeMap<CanId, Message>) -> Result<Option<(CanId, &'m mut Message)>, Fault> {
    let number = tokens.number(MESSAGE_ID)?;
    message_of(messages, number)
}

/// The signal `name` of `message`.
fn signal_of<'m>(message: &'m mut Message, name: &str) -> Result<&'m mut Signal, Fault> {
    let name = name_of(name);
    let signal = message.signals.iter_mut().find(|signal| signal.name == name);
    signal.ok_or(Fault::Unknown(Missing::Signal(name)))
}

/// The signal whose message and name come next; `None` for one of no message.
fn signal_at<'m>(tokens: &mut Tokens<'_>, messages: &'m mut BTreeMap<CanId, Message>) -> Result<Option<&'m mut Signal>, Fault> {
    let Some((_, message)) = message_at(tokens, messages)? else {
        return Ok(None);
    };
    signal_of(message, tokens.word(SIGNAL_NAME)?).map(Some)
}

/// Gives `signal` the named values of `table`. `copied` is how many came from tables before, the result how many now.
fn copy_table(table: &Table<'_>, signal: &mut Signal, copied: Count<Item, u32>) -> Result<Count<Item, u32>, Fault> {
    let more = Count::new(u32::try_from(table.len()).unwrap_or(u32::MAX));
    let copied = copied.saturating_add(more);
    if copied > COPIED_MAX || signal.labels.len().saturating_add(table.len()) > LABELS_MAX {
        return Err(Fault::TooMany("named values"));
    }
    signal.labels.extend(table.iter().map(|(value, label)| (*value, name_of(label))));
    Ok(copied)
}

/// Gives `signal` the named values that come next, `0 "Neutral" 1 "First" ;`.
fn read_labels(tokens: &mut Tokens<'_>, signal: &mut Signal) -> Result<(), Fault> {
    while let Some((value, label)) = tokens.named_value()? {
        if signal.labels.len() >= LABELS_MAX {
            return Err(Fault::TooMany("named values"));
        }
        signal.labels.push((value, name_of(label)));
    }
    Ok(())
}

/// Has the `values` of `selector` pick the signal `name` of `message`.
fn pick(message: &mut Message, name: &str, selector: String, values: Vec<RangeInclusive<u64>>) -> Result<(), Fault> {
    let is_there = message.signals.iter().any(|other| other.name == selector && other.multiplex.is_selector);
    let signal = signal_of(message, name)?;
    if !is_there {
        return Err(Fault::Unknown(Missing::Selector(selector)));
    }
    if signal.multiplex.by.as_ref().is_some_and(|by| by.selector.is_some()) {
        return Err(Fault::Twice(name_of(name)));
    }
    signal.multiplex.by = Some(Selection { selector: Some(selector), values });
    Ok(())
}

/// Makes `signal` the number that `code` stands for in a `SIG_VALTYPE_`.
fn set_float(signal: &mut Signal, code: u8) -> Result<(), Fault> {
    match (code, signal.layout.length.get()) {
        (0, _) => {}
        (1, 32) => signal.number = NumberKind::Single,
        (2, 64) => signal.number = NumberKind::Double,
        (1 | 2, _) => return Err(Fault::Signal(signal.name.clone(), SignalFault::FloatLength)),
        _ => return Err(Fault::Expected("0, 1 or 2")),
    }
    Ok(())
}

/// The comment of the message (`BO_`) or signal (`SG_`) that comes next; `None` for what has no comment here.
fn comment_place<'m>(
    about: &str,
    tokens: &mut Tokens<'_>,
    messages: &'m mut BTreeMap<CanId, Message>,
) -> Result<Option<&'m mut String>, Fault> {
    match about {
        "BO_" => Ok(message_at(tokens, messages)?.map(|(_, message)| &mut message.comment)),
        "SG_" => Ok(signal_at(tokens, messages)?.map(|signal| &mut signal.comment)),
        _ => Ok(None),
    }
}

/// Whether a text comes right after the next word, the identifier of a message: the name of a signal is missing.
fn names_no_signal(mut tokens: Tokens<'_>) -> bool {
    tokens.next();
    tokens.peek().is_some_and(|token| matches!(token.kind, Kind::Text(_)))
}

/// The comment `text` as it is kept: its lines end alike.
fn comment_of(text: &str) -> String {
    text.trim().replace("\r\n", "\n")
}

/// The word `kind` as the name of a table; `None` for a number and for the start of a statement.
fn table_name(kind: Kind<'_>) -> Option<&str> {
    match kind {
        Kind::Word(word) if !is_keyword(kind) && word.starts_with(|c: char| c.is_alphabetic() || c == '_') => Some(word),
        _ => None,
    }
}

/// `3-3, 5-7`, up to the semicolon.
fn ranges(tokens: &mut Tokens<'_>) -> Result<Vec<RangeInclusive<u64>>, Fault> {
    let mut found = Vec::new();
    loop {
        if found.len() >= RANGES_MAX {
            return Err(Fault::TooMany("ranges of a selector"));
        }
        found.push(range(tokens)?);
        match tokens.peek() {
            Some(token) if token.kind != Kind::Mark(';') => tokens.mark(',', "a comma or a semicolon")?,
            _ => return Ok(found),
        }
    }
}

/// `5-7`: the values from 5 to 7.
fn range(tokens: &mut Tokens<'_>) -> Result<RangeInclusive<u64>, Fault> {
    const WHAT: &str = "a range of values such as 5-7";
    let (first, last) = tokens.word(WHAT)?.split_once('-').ok_or(Fault::Expected(WHAT))?;
    let first: u64 = first.parse().ok().ok_or(Fault::Expected(WHAT))?;
    let last: u64 = last.parse().ok().ok_or(Fault::Expected(WHAT))?;
    if first <= last {
        Ok(first..=last)
    } else {
        Err(Fault::Expected(WHAT))
    }
}

/// A cycle time in whole milliseconds, also written `100.0`; 0 is none.
fn cycle(tokens: &mut Tokens<'_>) -> Result<Option<Millis<u32>>, Fault> {
    const WHAT: &str = "a cycle time in whole milliseconds";
    let word = tokens.word(WHAT)?;
    let whole = match word.split_once('.') {
        Some((whole, fraction)) if fraction.bytes().all(|digit| digit == b'0') => whole,
        _ => word,
    };
    let cycle = Millis::new(whole.parse::<u32>().ok().ok_or(Fault::Expected(WHAT))?);
    Ok((cycle > Millis::new(0)).then_some(cycle))
}
