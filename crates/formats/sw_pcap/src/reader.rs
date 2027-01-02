//! The reader of either format.

use crate::PcapError;
use crate::classic::Classic;
use crate::ng::{self, Ng};
use crate::packet::{Interface, Packet};
use crate::source::{Source, Stop};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The packets of a capture, one after another, in memory bounded by the longest one and what it is [fed](Self::feed) at once.
///
/// It opens no file: whoever has the bytes feeds them in their order whenever a [step](Self::step) is [hungry](Step::Hungry),
/// and says when they [end](Self::end).
#[derive(Debug, Default)]
pub struct Reader {
    source: Source,
    /// None until the file's first bytes came.
    format: Option<Format>,
    interfaces: Vec<Interface>,
    /// It read to the file's end or to an error.
    is_over: bool,
}

/// What a [step](Reader::step) came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<'r> {
    /// The next packet in the order of the file.
    Packet(Packet<'r>),
    /// It needs more of the file.
    Hungry,
    /// The file is over. So is it after an error.
    End,
}

/// The format of a capture.
#[derive(Debug, Clone, Copy)]
enum Format {
    Classic(Classic),
    Ng(Ng),
}

impl Reader {
    /// Takes the next bytes of the file.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.source.feed(bytes);
    }

    /// Says that the file has no more bytes.
    pub fn end(&mut self) {
        self.source.end();
    }

    /// Reads on to the next packet.
    ///
    /// # Errors
    ///
    /// The file is no capture, ends within a packet or is damaged. The packets read before it stand.
    pub fn step(&mut self) -> Result<Step<'_>, PcapError> {
        if self.is_over {
            return Ok(Step::End);
        }
        let read = Self::read(&mut self.source, &mut self.format, &mut self.interfaces);
        self.is_over = matches!(read, Err(Stop::End | Stop::Failed(_)));
        match read {
            Ok(packet) => Ok(Step::Packet(packet)),
            Err(Stop::Hungry) => Ok(Step::Hungry),
            Err(Stop::End) => Ok(Step::End),
            Err(Stop::Failed(error)) => Err(error),
        }
    }

    fn read<'s>(source: &'s mut Source, format: &mut Option<Format>, interfaces: &'s mut Vec<Interface>) -> Result<Packet<'s>, Stop> {
        let format = match format {
            Some(format) => format,
            None => format.insert(Self::begin(source, interfaces)?),
        };
        match format {
            Format::Classic(reader) => reader.next(source),
            Format::Ng(reader) => reader.next(source, interfaces),
        }
    }

    /// Reads what the file begins with.
    fn begin(source: &mut Source, interfaces: &mut Vec<Interface>) -> Result<Format, Stop> {
        // a file too short for the first four bytes is cut as any other, but tells of no format
        let not = |stop| {
            if matches!(stop, Stop::Hungry) {
                stop
            } else {
                PcapError::NotACapture.into()
            }
        };
        let at = source.begin().map_err(not)?;
        let first = source.front(4, at).map_err(not)?;
        let first = *first.first_chunk().ok_or(PcapError::NotACapture)?;
        if first == ng::SECTION {
            return Ng::begin(source).map(Format::Ng);
        }
        let (reader, interface) = Classic::begin(source, first)?;
        interfaces.push(interface);
        Ok(Format::Classic(reader))
    }

    /// The interfaces told so far, those of every section one after another.
    pub fn interfaces(&self) -> &[Interface] {
        &self.interfaces
    }

    /// Whether the file is of the format that tells of its interfaces, pcapng; false until its first bytes came.
    pub(crate) fn tells_interfaces(&self) -> bool {
        matches!(self.format, Some(Format::Ng(_)))
    }

    /// The sections of a pcapng file passed over so far, as they are of a version nobody knows here: their packets are not
    /// read.
    pub fn unknown_sections(&self) -> Count<Item, u64> {
        match &self.format {
            Some(Format::Ng(reader)) => reader.unknown(),
            Some(Format::Classic(_)) | None => Count::new(0),
        }
    }

    /// How far into the file it read.
    pub fn position(&self) -> Bytes<u64> {
        self.source.at()
    }
}
