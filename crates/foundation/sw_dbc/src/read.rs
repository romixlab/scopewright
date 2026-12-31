//! Reads a DBC file statement by statement, twice: first its messages, signals and tables of values, then what other
//! statements say of them, which may stand before them.

use crate::details::{Details, Tables};
use crate::identifier::{id_of, is_no_message, is_unmarked};
use crate::model::{Database, LABELS_MAX, MESSAGES_MAX, Message, Signal};
use crate::problem::{Fault, LineNumber, Problems, SignalFault, Unmarked};
use crate::signal_line;
use crate::text::{name_of, text_of};
use crate::token::{Kind, Tokens, is_keyword};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sw_can_items::{CAN_NAME_MAX, CAN_SIGNALS_MAX};
use ww_can_bus::{CanId, MAX_DATA_LEN};
use ww_si::units::Byte;
use ww_si::{Bytes, Count};

/// Longest file, in bytes; what follows is left out.
pub const FILE_MAX: usize = 16 * 1_024 * 1_024;

/// Most tables of values of a file.
const TABLES_MAX: usize = 20_000;

/// The longest data of a frame that is not CAN FD.
const CLASSIC_MAX: Count<Byte, u16> = Count::new(8);
/// The longest data of any frame.
const MAX_FRAME: Count<Byte, u16> = Count::new(MAX_DATA_LEN.get());

/// Reads the DBC file `bytes`, UTF-8 or Windows-1252, as far as it goes: a statement with a mistake is left out and
/// named in [Database::problems].
pub fn parse(bytes: &[u8]) -> Database {
    let kept = bytes.get(..FILE_MAX).unwrap_or(bytes);
    let text = text_of(kept);
    let tokens = Tokens::new(text.strip_prefix('\u{FEFF}').unwrap_or(&text));
    let mut reader = Reader {
        tokens,
        database: Database::default(),
        current: Current::None,
        tables: Tables::new(),
        problems: Problems::default(),
    };
    reader.read();
    let Reader { tokens: end, mut database, tables, problems, .. } = reader;
    let mut others = Details::new(tokens, &mut database.messages, &tables).read();
    if kept.len() < bytes.len() {
        others.tell(end.line(), Fault::TooLong);
    }
    let problems = problems.with(others);
    database.problems = problems.kept;
    database.more_problems = problems.more;
    database
}

/// The message the signals that follow belong to.
#[derive(Clone, Copy)]
enum Current {
    /// None was read yet.
    None,
    /// This one.
    Message(CanId),
    /// One that was left out: its signals go with it, without a word of their own.
    LeftOut,
}

/// A file being read for the first time.
struct Reader<'t> {
    tokens: Tokens<'t>,
    database: Database,
    current: Current,
    tables: Tables<'t>,
    problems: Problems,
}

impl Reader<'_> {
    /// Reads every message, signal and table of values, and passes over the other statements.
    fn read(&mut self) {
        while let Some(token) = self.tokens.next() {
            let read = match token.kind {
                Kind::Word("BO_") => self.message(token.line),
                Kind::Word("SG_") => self.signal(),
                Kind::Word("VAL_TABLE_") => self.table(),
                Kind::Word("NS_") => {
                    self.tokens.pass_names();
                    Ok(())
                }
                kind if is_keyword(kind) => Ok(()),
                _ => Err(Fault::Expected("a statement")),
            };
            if let Err(fault) = read {
                self.problems.tell(token.line, fault);
            }
            self.tokens.pass_statement();
        }
    }

    /// `BO_ 2364540158 EngineData: 8 ECU`
    fn message(&mut self, line: u32) -> Result<(), Fault> {
        self.current = Current::LeftOut;
        let number: u32 = self.tokens.number("the identifier of a message")?;
        if is_no_message(number) {
            return Ok(());
        }
        let id = id_of(number)?;
        let name = name_of(self.tokens.word("the name of a message")?);
        self.tokens.mark(':', "a colon")?;
        let length = self.length()?;
        let sender = self.tokens.word("the sender of a message").map(name_of).unwrap_or_default();
        let message = Message {
            name: self.new_name(id, name)?,
            length,
            // the name DBC files give a node that is not known
            sender: if sender == "Vector__XXX" { String::new() } else { sender },
            signals: Vec::new(),
            cycle: None,
            comment: String::new(),
        };
        self.database.messages.insert(id, message);
        self.current = Current::Message(id);
        self.note_unmarked(line, number);
        Ok(())
    }

    /// The length of a message: at most that of the longest frame.
    fn length(&mut self) -> Result<Bytes<u8>, Fault> {
        let length: u8 = self.tokens.number("the length of a message")?;
        if u16::from(length) > MAX_DATA_LEN.get() {
            return Err(Fault::Expected("a length of at most 64 bytes"));
        }
        Ok(Bytes::new(length))
    }

    /// Notes the message in `line` where its `number` is an identifier of 29 bits without the mark of one.
    fn note_unmarked(&mut self, line: u32, number: u32) {
        if !is_unmarked(number) {
            return;
        }
        let Ok(line) = LineNumber::try_new(line) else { return };
        let noted = self.database.unmarked.get_or_insert(Unmarked { line, messages: Count::new(0) });
        noted.messages = noted.messages.saturating_add(Count::new(1));
    }

    /// `name` for the message `id`, unless the file has that one already or too many.
    fn new_name(&self, id: CanId, name: String) -> Result<String, Fault> {
        if self.database.messages.contains_key(&id) {
            Err(Fault::Twice(name))
        } else if self.database.messages.len() >= MESSAGES_MAX {
            Err(Fault::TooMany("messages"))
        } else {
            Ok(name)
        }
    }

    /// `SG_ EngineSpeed : 24|16@1+ (0.125,0) [0|8031.875] "rpm" Dash`
    fn signal(&mut self) -> Result<(), Fault> {
        let id = match self.current {
            Current::Message(id) => id,
            Current::LeftOut => return Ok(()),
            Current::None => return Err(Fault::NoMessage),
        };
        let signal = signal_line::read(&mut self.tokens)?;
        let message = self.database.messages.get_mut(&id).ok_or(Fault::NoMessage)?;
        put(message, signal)
    }

    /// `VAL_TABLE_ Gears 1 "First" 0 "Neutral" ;`
    fn table(&mut self) -> Result<(), Fault> {
        let name = self.tokens.word("the name of a table of values")?;
        if self.tables.contains_key(name) {
            return Err(Fault::Twice(name_of(name)));
        }
        if self.tables.len() >= TABLES_MAX {
            return Err(Fault::TooMany("tables of values"));
        }
        let table = self.tables.entry(name).or_default();
        while let Some(value) = self.tokens.named_value()? {
            if table.len() >= LABELS_MAX {
                return Err(Fault::TooMany("named values"));
            }
            table.push(value);
        }
        Ok(())
    }
}

/// Adds `signal` to `message`.
///
/// # Errors
///
/// What is wrong with it. A signal that a frame can carry is added all the same: under another name where the file has its
/// name already, and past the end of the message where a frame may be that long.
fn put(message: &mut Message, mut signal: Signal) -> Result<(), Fault> {
    if message.signals.len() >= CAN_SIGNALS_MAX {
        return Err(Fault::TooMany("signals"));
    }
    let length = Count::new(u16::from(message.length.get()));
    let longest = if length <= CLASSIC_MAX { CLASSIC_MAX } else { MAX_FRAME };
    let Some(needs) = signal.layout.needs().filter(|needs| *needs <= longest) else {
        return Err(Fault::Signal(signal.name, SignalFault::Layout));
    };
    let mut told = Ok(());
    if needs > length {
        told = Err(Fault::Signal(signal.name.clone(), SignalFault::PastEnd));
    }
    if let Some(first) = message.signals.iter().find(|other| other.name == signal.name) {
        if (first.layout, first.number) == (signal.layout, signal.number) {
            return Err(Fault::Twice(signal.name));
        }
        let now = free_name(message, &signal.name);
        told = Err(Fault::Signal(core::mem::replace(&mut signal.name, now.clone()), SignalFault::Renamed(now)));
    }
    message.signals.push(signal);
    told
}

/// A name for another signal `name` of `message`: `Speed#2`, which no name of a DBC file should look like.
fn free_name(message: &Message, name: &str) -> String {
    let mut number = 2_u32;
    loop {
        let end = format!("#{number}");
        let room = CAN_NAME_MAX.saturating_sub(end.len());
        let now = format!("{}{end}", name.get(..name.floor_char_boundary(room)).unwrap_or_default());
        if message.signals.iter().all(|other| other.name != now) {
            return now;
        }
        number = number.saturating_add(1);
    }
}
