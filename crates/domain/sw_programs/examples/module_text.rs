//! Writes the text that the signature of a module program is made over (DATA-23) to its output: `module_text PROGRAM TARGET`.
//! `just module-sign` gives it to minisign.

use std::io::Write as _;
use std::path::Path;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [program, target] = args.as_slice() else {
        return Err("give the program and the system it is for, such as linux-x86_64".into());
    };
    let target = target.to_str().ok_or("the name of the system is no text")?;
    let text = sw_programs::module_text(Path::new(program), target)?;
    std::io::stdout().write_all(text.as_bytes())?;
    Ok(())
}
