//! An export program whose formats break off in every way, for the tests of the programs that exports start (FILE-15).
//!
//! With the first argument `relay` it is the relay of the app instead, as `scopewright` is in a real run.

use eventfull_export_module::api::{BlockOwned, FilePlanOwned, FormatInfoOwned, Preview, RequestOwned, ShapeKind, Takes, VerdictOwned};
use eventfull_export_module::{End, Files, Format, Module, OutFile, Result, Writer, failed};
use std::io::Write as _;
use std::process::ExitCode;

/// The first argument that makes it the relay.
const RELAY: &str = "relay";
/// The extension of the files it writes.
const EXTENSION: &str = "txt";
/// The exit code of the crash.
const CRASHED: i32 = 70;
/// The bytes of one write of the flood.
const FLOOD_LEN: usize = 64 << 10;

/// What a format does once all rows are in: a part of the file is on the disk then.
#[derive(Debug, Clone, Copy)]
enum Bad {
    /// Nothing wrong: the file is whole.
    Honest,
    /// Never answers.
    Stuck,
    /// Crashes, with a last word on standard error.
    Crash,
    /// Writes to the app and to standard error without end.
    Flood,
    /// Announces a message far longer than any, and sends none.
    Lies,
    /// Writes a file beside itself, by its path.
    Writes,
}

impl Bad {
    const fn id(self) -> &'static str {
        match self {
            Self::Honest => "honest",
            Self::Stuck => "stuck",
            Self::Crash => "crash",
            Self::Flood => "flood",
            Self::Lies => "lies",
            Self::Writes => "writes",
        }
    }
}

impl Format for Bad {
    fn info(&self) -> FormatInfoOwned {
        FormatInfoOwned {
            id: self.id().into(),
            label: format!("{self:?}"),
            about: "Breaks off at the end.".into(),
            extensions: vec![EXTENSION.into()],
            media_type: "text/plain".into(),
            takes: vec![Takes { shape: ShapeKind::Table, tracks_max: 1 }],
            preview: Preview::Text,
            settings: vec![],
        }
    }

    fn check(&self, _request: &RequestOwned) -> Result<VerdictOwned> {
        let file = FilePlanOwned { suffix: String::new(), extension: EXTENSION.into() };
        Ok(VerdictOwned { losses: vec![], files: vec![file] })
    }

    fn begin(&self, _request: RequestOwned, files: Files) -> Result<Box<dyn Writer>> {
        Ok(Box::new(Writing { how: *self, file: files.file(0) }))
    }
}

/// A file being written.
struct Writing {
    how: Bad,
    file: OutFile,
}

impl Writer for Writing {
    fn block(&mut self, _block: BlockOwned) -> Result<()> {
        self.file.write_all(b"a block\n").map_err(failed)
    }

    fn end(&mut self) -> Result<End> {
        match self.how {
            Bad::Honest => {}
            Bad::Stuck => stay(),
            Bad::Crash => crash(),
            Bad::Flood => flood(),
            Bad::Lies => {
                // the head of a message: its length, then its kind
                send(&[0xff, 0xff, 0xff, 0x7f, 2]);
                stay();
            }
            Bad::Writes => write_beside()?,
        }
        Ok(End::Done { losses: vec![] })
    }
}

/// Ends the process at once. An exit code and no signal: that leaves no core dump and no desktop notice.
#[expect(
    clippy::exit,
    clippy::print_stderr,
    reason = "a program that dies in the middle is what the app is tested with"
)]
fn crash() -> ! {
    eprintln!("the last word of the crash");
    std::process::exit(CRASHED)
}

/// Never comes back; the app ends the program.
fn stay() -> ! {
    loop {
        std::thread::park();
    }
}

/// Whether the app still takes `bytes`.
fn send(bytes: &[u8]) -> bool {
    let mut out = std::io::stdout();
    out.write_all(bytes).and_then(|()| out.flush()).is_ok()
}

fn flood() -> ! {
    let junk = vec![0x5a; FLOOD_LEN];
    while send(&junk) {
        // the app keeps the end of it only
        std::io::stderr().write_all(&junk).ok();
    }
    stay()
}

/// Writes a file beside the program, which the app does not let it.
fn write_beside() -> Result<()> {
    let program = std::env::args_os().next().map(std::path::PathBuf::from);
    let beside = program.ok_or_else(|| failed("no path to write to"))?.with_file_name("written");
    std::fs::write(&beside, "here").map_err(|error| failed(format!("no file beside the program: {:?}", error.kind())))
}

fn module() -> Module {
    let module = Module::new("tech.vhrd.bad-export", "Bad export", "1.0.0", "MIT");
    let all = [Bad::Honest, Bad::Stuck, Bad::Crash, Bad::Flood, Bad::Lies, Bad::Writes];
    all.into_iter().fold(module, Module::format)
}

#[expect(clippy::print_stderr, reason = "the relay's one error, as the app prints it")]
fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|first| first == RELAY) {
        let error = eventfull_module_host::relay_main(args);
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    eventfull_export_program::run(module())
}
