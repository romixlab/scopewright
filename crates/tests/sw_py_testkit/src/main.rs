//! Writes the made projects into the folder named, for the Python tests (SCR-11).

use std::path::Path;
use sw_py_testkit::{Failed, write_all};

fn main() -> Result<(), Failed> {
    let folder = std::env::args_os().nth(1).ok_or("usage: sw_py_testkit FOLDER")?;
    write_all(Path::new(&folder))
}
