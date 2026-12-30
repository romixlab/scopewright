//! Reads a DBC file statement by statement.

use crate::model::{Database, LABELS_MAX, MESSAGES_MAX, Message, Signal};
use crate::problem::{Fault, LineNumber, PROBLEMS_MAX, Problem};
use crate::signal_line;
use crate::token::{Kind, Tokens, is_keyword};
use alloc::borrow::{Cow, ToOwned as _};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use sw_items::can::{CAN_NAME_MAX, CAN_SIGNALS_MAX};
use ww_can_bus::{CanId, MAX_DATA_LEN};
use ww_si::Bytes;

/// Longest file, in bytes; what follows is left out.
pub const FILE_MAX: usize = 16 * 1_024 * 1_024;

/// The bit of a file's identifier that says it has 29 bits.
const EXTENDED: u32 = 1 << 31;
/// The identifier of the message that holds the signals of no message.
const NO_MESSAGE: u32 = 0xC000_0000;

/// Reads the DBC file `bytes`, UTF-8 or Latin-1, as far as it goes: a statement with a mistake is left out and named in
/// [Database::problems].
pub fn parse(bytes: &[u8]) -> Database {
    let kept = bytes.get(..FILE_MAX).unwrap_or(bytes);
    let text = text_of(kept);
    let mut reader = Reader {
        tokens: Tokens::new(text.strip_prefix('\u{FEFF}').unwrap_or(&text)),
        database: Database::default(),
        current: Current::None,
    };
    reader.read();
    if kept.len() < bytes.len() {
        let line = reader.tokens.line();
        reader.tell(line, Fault::TooLong);
    }
    reader.database
}

/// The characters of `bytes`: UTF-8 where they are that, else one for each byte, as Latin-1 has them.
fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    match core::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(bytes.iter().map(|byte| char::from(*byte)).collect()),
    }
}

/// `name`, cut to the longest an item holds.
pub(crate) fn name_of(name: &str) -> String {
    name.get(..name.floor_char_boundary(CAN_NAME_MAX)).unwrap_or_default().to_owned()
}

/// The frames of the identifier `id` of a file.
fn id_of(id: u32) -> Result<CanId, Fault> {
    let found = if id & EXTENDED == 0 {
        u16::try_from(id).ok().and_then(CanId::standard)
    } else {
        CanId::extended(id & !EXTENDED)
    };
    found.ok_or(Fault::Identifier(id))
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

/// A file being read.
struct Reader<'t> {
    tokens: Tokens<'t>,
    database: Database,
    current: Current,
}

impl Reader<'_> {
    /// Reads every statement.
    fn read(&mut self) {
        while let Some(token) = self.tokens.next() {
            let line = token.line;
            let read = match token.kind {
                Kind::Word("BO_") => self.message(),
                Kind::Word("SG_") => self.signal(),
                Kind::Word("VAL_") => self.labels(),
                Kind::Word("NS_") => {
                    self.names();
                    Ok(())
                }
                // TODO(CAN-6): read these; without them some signals of the file decode wrong, so it is told
                Kind::Word(keyword @ ("SIG_VALTYPE_" | "SG_MUL_VAL_")) => Err(Fault::Unsupported(keyword.to_owned())),
                kind if is_keyword(kind) => Ok(()),
                _ => Err(Fault::Expected("a statement")),
            };
            if let Err(fault) = read {
                self.tell(line, fault);
            }
            self.pass_statement();
        }
    }

    /// Notes `fault` in `line`.
    fn tell(&mut self, line: u32, fault: Fault) {
        let Ok(line) = LineNumber::try_new(line) else { return };
        if self.database.problems.len() < PROBLEMS_MAX {
            self.database.problems.push(Problem { line, fault });
        } else {
            self.database.more_problems = self.database.more_problems.saturating_add(ww_si::Count::new(1));
        }
    }

    /// Passes over the rest of a statement: up to a line that starts with the word of another.
    fn pass_statement(&mut self) {
        while let Some(token) = self.tokens.peek() {
            if token.is_first && is_keyword(token.kind) {
                return;
            }
            self.tokens.next();
        }
    }

    /// Passes over the list of `NS_`: the words of statements, each on a line of its own, up to the first statement.
    fn names(&mut self) {
        while let Some(token) = self.tokens.peek() {
            if matches!(token.kind, Kind::Word("BS_" | "BU_" | "BO_")) {
                return;
            }
            self.tokens.next();
        }
    }

    /// `BO_ 2364540158 EngineData: 8 ECU`
    fn message(&mut self) -> Result<(), Fault> {
        self.current = Current::LeftOut;
        let number: u32 = self.tokens.number("the identifier of a message")?;
        if number == NO_MESSAGE {
            return Ok(());
        }
        let id = id_of(number)?;
        let name = name_of(self.tokens.word("the name of a message")?);
        self.tokens.mark(':', "a colon")?;
        let length: u8 = self.tokens.number("the length of a message")?;
        if u16::from(length) > MAX_DATA_LEN.get() {
            return Err(Fault::Expected("a length of at most 64 bytes"));
        }
        let sender = self.tokens.word("the sender of a message").map(name_of).unwrap_or_default();
        let message = Message {
            name: self.new_name(id, name)?,
            length: Bytes::new(length),
            // the name DBC files give a node that is not known
            sender: if sender == "Vector__XXX" { String::new() } else { sender },
            signals: Vec::new(),
            cycle: None,
            comment: String::new(),
        };
        self.database.messages.insert(id, message);
        self.current = Current::Message(id);
        Ok(())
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
        if message.signals.iter().any(|other| other.name == signal.name) {
            return Err(Fault::Twice(signal.name));
        }
        if message.signals.len() >= CAN_SIGNALS_MAX {
            return Err(Fault::TooMany("signals"));
        }
        let fits = |needs: ww_si::Count<ww_si::units::Byte, u16>| needs.get() <= u16::from(message.length.get());
        if !signal.layout.needs().is_some_and(fits) {
            return Err(Fault::Layout(signal.name));
        }
        message.signals.push(signal);
        Ok(())
    }

    /// `VAL_ 2364540158 Gear 0 "Neutral" 1 "First" ;`, or the values of a variable of the environment, passed over.
    fn labels(&mut self) -> Result<(), Fault> {
        let Ok(number) = self.tokens.word("the identifier of a message")?.parse::<u32>() else {
            return Ok(());
        };
        let name = self.tokens.word("the name of a signal")?;
        let signal = signal_of(&mut self.database, number, name)?;
        while let Some(token) = self.tokens.peek()
            && token.kind != Kind::Mark(';')
        {
            let value = self.tokens.number("a number or a semicolon")?;
            let label = self.tokens.text()?;
            if signal.labels.len() >= LABELS_MAX {
                return Err(Fault::TooMany("named values"));
            }
            signal.labels.push((value, name_of(label)));
        }
        Ok(())
    }
}

/// The signal `name` of the message that the file numbers `number`.
fn signal_of<'d>(database: &'d mut Database, number: u32, name: &str) -> Result<&'d mut Signal, Fault> {
    let message = database.messages.get_mut(&id_of(number)?).ok_or(Fault::UnknownMessage(number))?;
    let signal = message.signals.iter_mut().find(|signal| signal.name == name);
    signal.ok_or_else(|| Fault::UnknownSignal(name.to_string()))
}
