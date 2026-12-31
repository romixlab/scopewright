//! The list of the module programs that Scopewright withdrew (DATA-23): its text, and the reader that takes no other form.
//!
//! - The text names its purpose first, so a signature made for a module, a release or anything else counts for no list, and one
//!   of a list for nothing else.
//! - Each list has a number, and a later one has a higher number. Who holds a list takes none with a lower one.
//! - A program is named by the hash of its files, as the list of allowed programs names it: a copy without its signature is
//!   withdrawn too.
//! - There is one text for one list. What this reader takes, [WithdrawnList::to_text] writes again byte for byte.

use core::fmt;
use eventfull_module_api::{VERSION_MAX, is_id, misleads};
use eventfull_module_host::{ModuleHash, read_module};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The first line of each list: what its signature is for, and the form of the text.
const PURPOSE: &str = "scopewright withdrawn modules v1";
/// The most bytes of a list. With its signature it fits into what the manifest of a release carries, 32 KiB.
pub const WITHDRAWN_BYTES_MAX: usize = 28 << 10;
/// The most programs of a list.
const PROGRAMS_MAX: usize = 256;
/// The most bytes of the reason a program was withdrawn for.
const REASON_BYTES_MAX: usize = 300;
/// The hex digits of a hash.
const HASH_DIGITS: usize = 64;

/// The number of a list: a later one is higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListNumber(u64);

impl ListNumber {
    /// The number of the first list.
    const FIRST: Self = Self(1);

    /// The number `text` says, written as [Display](fmt::Display) does.
    fn parse(text: &str) -> Option<Self> {
        let number = Self(text.parse().ok()?);
        (number >= Self::FIRST && number.to_string() == text).then_some(number)
    }
}

impl fmt::Display for ListNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A day, written like 2026-12-31.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day(String);

impl Day {
    /// The day `text` names; `None` for one that no calendar has.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let is_formed = |(at, byte): (usize, u8)| if matches!(at, 4 | 7) { byte == b'-' } else { byte.is_ascii_digit() };
        if text.len() != 10 || !text.bytes().enumerate().all(is_formed) {
            return None;
        }
        let part = |range: core::ops::Range<usize>| text.get(range)?.parse::<u16>().ok();
        let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
        let last = last_day(year, month)?;
        (1..=last).contains(&day).then(|| Self(text.to_owned()))
    }
}

/// The last day of `month` in `year`; `None` for a month that no calendar has.
const fn last_day(year: u16, month: u16) -> Option<u16> {
    let last = match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    Some(last)
}

/// Whether February of `year` has 29 days.
const fn is_leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the list says of one program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    /// The id of its module.
    pub module: String,
    /// The version that was withdrawn.
    pub version: String,
    /// Since when.
    pub since: Day,
    /// Why, in one sentence.
    pub reason: String,
}

/// The withdrawn programs, each by the hash of its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithdrawnList {
    number: ListNumber,
    programs: BTreeMap<String, Withdrawal>,
}

impl WithdrawnList {
    /// The list that `text` holds. Nobody vouches for the text before its signature is checked.
    ///
    /// # Errors
    ///
    /// Why it is none, for a person: too long, of another purpose, cut, or with an entry that does not read.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > WITHDRAWN_BYTES_MAX {
            return Err("it is too long".to_owned());
        }
        let whole = text.strip_suffix('\n').ok_or("its last line is cut")?;
        let mut lines = whole.split('\n');
        if lines.next() != Some(PURPOSE) {
            return Err("it is no list of withdrawn programs that this version knows".to_owned());
        }
        let number = lines.next().and_then(|line| line.strip_prefix("number ")).and_then(ListNumber::parse);
        let number = number.ok_or("it has no number")?;
        let mut programs = BTreeMap::new();
        while let Some(first) = lines.next() {
            let (hash, withdrawal) = entry(first, &mut lines).ok_or_else(|| format!("entry {} does not read", programs.len() + 1))?;
            // in the order of the hashes, so none is there twice
            if programs.last_key_value().is_some_and(|(last, _)| *last >= hash) {
                return Err(format!("entry {} is not in its order", programs.len() + 1));
            }
            programs.insert(hash, withdrawal);
            if programs.len() > PROGRAMS_MAX {
                return Err("it has too many entries".to_owned());
            }
        }
        Ok(Self { number, programs })
    }

    /// The text of the list, which its signature is made over.
    pub fn to_text(&self) -> String {
        let entries = self.programs.iter().map(|(hash, withdrawal)| {
            let Withdrawal { module, version, since, reason } = withdrawal;
            format!("program {hash}\nid {module}\nversion {version}\nsince {since}\nreason {reason}\n")
        });
        let head = format!("{PURPOSE}\nnumber {}\n", self.number);
        [head].into_iter().chain(entries).collect()
    }

    /// Its number.
    pub const fn number(&self) -> ListNumber {
        self.number
    }

    /// What it says of the program whose files have `hash`.
    pub(crate) fn of(&self, hash: &ModuleHash) -> Option<&Withdrawal> {
        self.programs.get(&hash.to_string())
    }
}

/// The entry that begins with the line `first` and goes on in `lines`.
fn entry<'a>(first: &str, lines: &mut impl Iterator<Item = &'a str>) -> Option<(String, Withdrawal)> {
    let hash = first.strip_prefix("program ").filter(|hash| is_hash(hash))?;
    let mut field = |name: &str| lines.next()?.strip_prefix(name);
    let module = field("id ").filter(|id| is_id(id))?;
    let version = field("version ").filter(|version| is_plain(version, VERSION_MAX))?;
    let since = field("since ").and_then(Day::parse)?;
    let reason = field("reason ").filter(|reason| is_plain(reason, REASON_BYTES_MAX))?;
    let withdrawal = Withdrawal {
        module: module.to_owned(),
        version: version.to_owned(),
        since,
        reason: reason.to_owned(),
    };
    Some((hash.to_owned(), withdrawal))
}

/// Whether `text` is a hash as [ModuleHash] writes it.
pub(crate) fn is_hash(text: &str) -> bool {
    text.len() == HASH_DIGITS && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `text` is one line of at most `bytes_max` bytes that a person reads as it is.
fn is_plain(text: &str, bytes_max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= bytes_max && !text.chars().any(misleads)
}

/// The text of the list that follows `old`, the text of the last one, or of the first list: the programs at `programs` are
/// withdrawn too, from the day `since` on, for `reason`. One that `old` has already gets the new day and reason, so a person who
/// allowed it by hand is asked again. The release tools sign this text.
///
/// # Errors
///
/// `old` is no list, a program or its shape file does not read, the day or the reason has not the form of a list, or the list
/// is full.
pub fn withdraw(old: Option<&str>, programs: &[PathBuf], (since, reason): (&str, &str)) -> Result<String, String> {
    let old = old
        .map(WithdrawnList::parse)
        .transpose()
        .map_err(|why| format!("the last list does not read: {why}"))?;
    if programs.is_empty() {
        return Err("name the programs to withdraw".to_owned());
    }
    let since = Day::parse(since).ok_or("the day must be written like 2026-12-31")?;
    let mut list = match old {
        None => WithdrawnList { number: ListNumber::FIRST, programs: BTreeMap::new() },
        Some(last) => WithdrawnList {
            number: ListNumber(last.number.0.checked_add(1).ok_or("the number of the list ends here")?),
            programs: last.programs,
        },
    };
    for program in programs {
        let file = read_module(program).map_err(|error| format!("{} does not read: {error}", program.display()))?;
        let withdrawal = Withdrawal {
            module: file.shape.module,
            version: file.shape.version,
            since: since.clone(),
            reason: reason.to_owned(),
        };
        list.programs.insert(file.hash.to_string(), withdrawal);
    }
    let text = list.to_text();
    match WithdrawnList::parse(&text) {
        Ok(read) if read == list => Ok(text),
        Ok(_) => Err("the reason must be one line".to_owned()),
        Err(why) => Err(format!(
            "the app would not read the new list, as {why}. The reason must be one line of at most {REASON_BYTES_MAX} bytes"
        )),
    }
}
