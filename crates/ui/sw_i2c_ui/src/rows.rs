//! The commander's rows: each a saved transaction as a person edits it, in text, with what its last send came to.

use sw_api::sw_library_api::{
    I2C_TRANSACTIONS_MAX, I2C_WRITE_MAX, I2C_WRITE_READ_MAX, I2cListOwned, I2cTransactionKindOwned, I2cTransactionOwned, NAME_MAX,
};
use sw_i2c::Reply;
use sw_i2c::text::{address_text, bytes_text, parse_address, parse_bytes, parse_len};
use ww_api::prelude::MaxLen;

/// What a transaction does on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Write,
    Read,
    WriteRead,
}

impl Kind {
    pub(crate) const ALL: [Self; 3] = [Self::Write, Self::Read, Self::WriteRead];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Read => "read",
            Self::WriteRead => "write-read",
        }
    }

    pub(crate) const fn about(self) -> &'static str {
        match self {
            Self::Write => "Start, the address, the bytes, stop",
            Self::Read => "Start, the address with the read bit, the bytes read, stop",
            Self::WriteRead => "Writes the register's address, then a repeated start and reads from it",
        }
    }

    /// Whether it writes bytes first.
    pub(crate) const fn writes(self) -> bool {
        matches!(self, Self::Write | Self::WriteRead)
    }

    /// Whether it reads.
    pub(crate) const fn reads(self) -> bool {
        matches!(self, Self::Read | Self::WriteRead)
    }

    /// Most bytes it writes.
    const fn write_max(self) -> usize {
        match self {
            Self::WriteRead => I2C_WRITE_READ_MAX,
            Self::Write | Self::Read => I2C_WRITE_MAX,
        }
    }
}

/// Where the last send of a row stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Last {
    /// Sent as request `ticket`, not yet answered.
    Waiting { ticket: u64 },
    /// The device answered.
    Replied(Reply),
    /// The request failed: the gate, the slot or the bytes.
    Failed(String),
}

/// A transaction as the person edits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// Stays with the row while rows come and go, for the answers of its sends.
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) addr: String,
    pub(crate) kind: Kind,
    /// The bytes written: a write's data, a write-read's register.
    pub(crate) bytes: String,
    /// How many bytes a read reads, in decimal.
    pub(crate) len: String,
    pub(crate) last: Option<Last>,
}

impl Row {
    /// A new row, a write-read of one byte: what most sends are.
    pub(crate) fn new(id: u64) -> Self {
        Self {
            id,
            name: String::new(),
            addr: String::new(),
            kind: Kind::WriteRead,
            bytes: String::new(),
            len: "1".to_owned(),
            last: None,
        }
    }

    /// The row of the saved `transaction`.
    pub(crate) fn saved(id: u64, transaction: &I2cTransactionOwned) -> Self {
        let (kind, bytes, len) = match &transaction.kind {
            I2cTransactionKindOwned::Write { data } => (Kind::Write, bytes_text(data), String::new()),
            I2cTransactionKindOwned::Read { len } => (Kind::Read, String::new(), len.get().to_string()),
            I2cTransactionKindOwned::WriteRead { write, len } => (Kind::WriteRead, bytes_text(write), len.get().to_string()),
            I2cTransactionKindOwned::Unknown(_) => (Kind::Read, String::new(), String::new()),
        };
        let name = transaction.name.as_str().to_owned();
        Self {
            id,
            name,
            addr: address_text(transaction.addr),
            kind,
            bytes,
            len,
            last: None,
        }
    }

    /// The transaction the row names, or why it names none.
    pub(crate) fn transaction(&self) -> Result<I2cTransactionOwned, String> {
        let addr = parse_address(&self.addr).map_err(|e| format!("address: {e}"))?;
        let name = MaxLen::new(self.name.trim().to_owned()).map_err(|_too_long| format!("name: at most {NAME_MAX} bytes"))?;
        Ok(I2cTransactionOwned { name, addr, kind: self.kind()? })
    }

    /// What the transaction does, from the kind, the bytes and the length.
    fn kind(&self) -> Result<I2cTransactionKindOwned, String> {
        let bytes = if self.kind.writes() {
            parse_bytes(&self.bytes, self.kind.write_max()).map_err(|e| format!("bytes: {e}"))?
        } else {
            Vec::new()
        };
        let len = || parse_len(&self.len, sw_i2c::READ_MAX).map_err(|e| format!("length: {e}"));
        Ok(match self.kind {
            Kind::Write => I2cTransactionKindOwned::Write { data: bounded(bytes)? },
            Kind::Read => I2cTransactionKindOwned::Read { len: len()? },
            Kind::WriteRead if bytes.is_empty() => return Err("bytes: a write-read writes the register first".to_owned()),
            Kind::WriteRead => I2cTransactionKindOwned::WriteRead { write: bounded(bytes)?, len: len()? },
        })
    }
}

/// `bytes` within the limit `N`, which [parse_bytes] held them to.
pub(crate) fn bounded<const N: usize>(bytes: Vec<u8>) -> Result<MaxLen<Vec<u8>, N>, String> {
    MaxLen::new(bytes).map_err(|_too_many| format!("bytes: at most {N}"))
}

/// The list `rows` make, or why they make none: the first row that names no transaction, from 1.
pub(crate) fn list(rows: &[Row]) -> Result<I2cListOwned, String> {
    let transactions = rows
        .iter()
        .zip(1..)
        .map(|(row, at)| row.transaction().map_err(|why| format!("row {at}: {why}")))
        .collect::<Result<Vec<_>, _>>()?;
    let transactions = MaxLen::new(transactions).map_err(|_too_many| format!("at most {I2C_TRANSACTIONS_MAX} rows"))?;
    Ok(I2cListOwned { transactions })
}

/// `reply` as a person reads it, for a transaction of `kind`.
pub(crate) fn reply_text(reply: &Reply, kind: Kind) -> String {
    match reply {
        Reply::Done(read) if kind.reads() => bytes_text(read),
        Reply::Done(_) => "done".to_owned(),
        Reply::Nack { byte: Some(0), .. } => "NACK on the address".to_owned(),
        Reply::Nack { byte: Some(byte), .. } => format!("NACK on byte {byte}"),
        Reply::Nack { byte: None, .. } => "NACK".to_owned(),
        Reply::Failed(error) => error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Row, list, reply_text};
    use sw_i2c::Reply;

    fn row(kind: Kind, bytes: &str, len: &str) -> Row {
        Row {
            addr: "0x68".to_owned(),
            kind,
            bytes: bytes.to_owned(),
            len: len.to_owned(),
            ..Row::new(1)
        }
    }

    #[test]
    fn a_saved_transaction_reads_back_as_its_row() {
        for kind in Kind::ALL {
            let edited = Row { name: "WHO_AM_I".to_owned(), ..row(kind, "75", "2") };
            let saved = edited.transaction().expect("a transaction");
            let back = Row::saved(1, &saved);
            assert_eq!(back.transaction(), Ok(saved), "{kind:?}");
            assert_eq!(back.name, "WHO_AM_I");
        }
    }

    #[test]
    fn a_row_says_which_field_names_no_transaction() {
        let no_register = row(Kind::WriteRead, "", "1").transaction();
        assert!(no_register.is_err_and(|why| why.starts_with("bytes")));
        assert!(row(Kind::Read, "", "0").transaction().is_err_and(|why| why.starts_with("length")));
        assert!(
            Row { addr: "0x80".to_owned(), ..row(Kind::Read, "", "1") }
                .transaction()
                .is_err_and(|why| why.starts_with("address"))
        );
        let rows = [row(Kind::Read, "", "1"), row(Kind::Write, "zz", "")];
        assert!(list(&rows).is_err_and(|why| why.starts_with("row 2: bytes")));
    }

    #[test]
    fn a_reply_reads_as_the_bytes_read_or_where_the_chip_refused() {
        assert_eq!(reply_text(&Reply::Done(vec![0x71, 0x02]), Kind::WriteRead), "71 02");
        assert_eq!(reply_text(&Reply::Done(Vec::new()), Kind::Write), "done");
        assert_eq!(reply_text(&Reply::Nack { part: 0, byte: Some(0) }, Kind::Read), "NACK on the address");
        assert_eq!(reply_text(&Reply::Nack { part: 0, byte: Some(2) }, Kind::Write), "NACK on byte 2");
    }
}
