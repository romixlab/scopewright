//! Writes the next list of withdrawn module programs (DATA-23), which nobody signed yet, to its output:
//! `withdrawn_modules LAST SINCE REASON PROGRAM...`. LAST is the file of the last list, or a path where none is yet.
//! `just module-withdraw` gives the text to minisign.

use std::io::Write as _;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(last), Some(since), Some(reason)) = (args.next(), args.next(), args.next()) else {
        return Err("give the file of the last list, the day, the reason in one sentence, and the programs".into());
    };
    let since = since.to_str().ok_or("the day is no text")?;
    let reason = reason.to_str().ok_or("the reason is no text")?;
    let last = match std::fs::read_to_string(&last) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let programs: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let text = sw_programs::withdraw(last.as_deref(), &programs, (since, reason))?;
    std::io::stdout().write_all(text.as_bytes())?;
    Ok(())
}
