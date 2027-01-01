//! An export program whose formats break off in every way, for the tests of the programs that exports start (FILE-15).
//!
//! With the first argument `relay` it is the relay of the app instead, as `scopewright` is in a real run.

use eventfull_export_module::api::{
    BlockOwned, FilePlanOwned, FormatInfoOwned, Preview, RequestOwned, ShapeKind, ShapeOwned, Takes, VerdictOwned,
};
use eventfull_export_module::module_api::{NeedsOwned, PermissionKindOwned, PermissionOwned};
use eventfull_export_module::{End, Files, Format, Module, OutFile, Result, Writer, failed};
use std::io::Write as _;
use std::process::ExitCode;

/// The first argument that makes it the relay.
const RELAY: &str = "relay";
/// The extension of the files most formats write.
const EXTENSION: &str = "txt";
/// The exit code of the crash.
const CRASHED: i32 = 70;
/// The bytes of one write of the flood.
const FLOOD_LEN: usize = 64 << 10;

/// What a format does, the first six once all rows are in: a part of the file is on the disk then.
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
    /// Writes two files.
    Pair,
    /// Names one file when it is asked, and two when the export starts.
    Grows,
    /// Names one file for a table of at most [FEW] rows, and two for a longer one.
    Turns,
    /// Names a file that a desktop opens as a program.
    Opens,
    /// Never answers which files it writes.
    Waits,
    /// Nothing wrong: the file is Markdown.
    Notes,
}

/// What follows the name of the second file.
const SECOND: &str = "_2";
/// The rows up to which [Bad::Turns] writes one file.
const FEW: u64 = 2;

impl Bad {
    const fn id(self) -> &'static str {
        match self {
            Self::Honest => "honest",
            Self::Stuck => "stuck",
            Self::Crash => "crash",
            Self::Flood => "flood",
            Self::Lies => "lies",
            Self::Writes => "writes",
            Self::Pair => "pair",
            Self::Grows => "grows",
            Self::Turns => "turns",
            Self::Opens => "opens",
            Self::Waits => "waits",
            Self::Notes => "notes",
        }
    }

    /// The extension of the files it writes.
    const fn extension(self) -> &'static str {
        match self {
            Self::Opens => "desktop",
            Self::Notes => "md",
            _ => EXTENSION,
        }
    }

    /// Whether it writes a second file for `request`.
    fn has_second(self, request: &RequestOwned) -> bool {
        match self {
            Self::Pair => true,
            // the title comes with the start of an export only
            Self::Grows => !request.title.is_empty(),
            Self::Turns => request
                .tracks
                .iter()
                .any(|track| matches!(track.shape, ShapeOwned::Table { rows: Some(rows), .. } if rows > FEW)),
            _ => false,
        }
    }
}

impl Format for Bad {
    fn info(&self) -> FormatInfoOwned {
        FormatInfoOwned {
            id: self.id().into(),
            label: format!("{self:?}"),
            about: "Breaks off at the end.".into(),
            extensions: vec![if matches!(self, Self::Notes) { self.extension() } else { EXTENSION }.into()],
            media_type: "text/plain".into(),
            takes: vec![Takes { shape: ShapeKind::Table, tracks_max: 1 }],
            preview: Preview::Text,
            settings: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> Result<VerdictOwned> {
        if matches!(self, Self::Waits) {
            stay();
        }
        let extension = self.extension();
        let file = |suffix: &str| FilePlanOwned { suffix: suffix.into(), extension: extension.into() };
        let mut files = vec![file("")];
        if self.has_second(request) {
            files.push(file(SECOND));
        }
        Ok(VerdictOwned { losses: vec![], files, about: vec![] })
    }

    fn begin(&self, request: RequestOwned, files: Files) -> Result<Box<dyn Writer>> {
        let second = self.has_second(&request).then(|| files.file(1));
        Ok(Box::new(Writing { how: *self, file: files.file(0), second }))
    }
}

/// A file being written.
struct Writing {
    how: Bad,
    file: OutFile,
    second: Option<OutFile>,
}

impl Writer for Writing {
    fn block(&mut self, _block: BlockOwned) -> Result<()> {
        for file in std::iter::once(&mut self.file).chain(&mut self.second) {
            file.write_all(b"a block\n").map_err(failed)?;
        }
        Ok(())
    }

    fn end(&mut self) -> Result<End> {
        match self.how {
            Bad::Honest | Bad::Pair | Bad::Grows | Bad::Turns | Bad::Opens | Bad::Waits | Bad::Notes => {}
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
    // only what a module asks for can be granted
    let network = PermissionOwned {
        kind: PermissionKindOwned::Network,
        required: false,
        reason: "For the tests of programs with the network.".into(),
    };
    let needs = NeedsOwned { permissions: vec![network], ..NeedsOwned::default() };
    let module = Module::new("tech.vhrd.bad-export", "Bad export", "1.0.0", "MIT").needs(needs);
    let all = [
        Bad::Honest,
        Bad::Stuck,
        Bad::Crash,
        Bad::Flood,
        Bad::Lies,
        Bad::Writes,
        Bad::Pair,
        Bad::Grows,
        Bad::Turns,
        Bad::Opens,
        Bad::Waits,
        Bad::Notes,
    ];
    all.into_iter().fold(module, Module::format)
}

/// Serves the formats, or relays.
#[expect(clippy::print_stderr, reason = "the relay's one error, as the app prints it")]
pub(crate) fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|first| first == RELAY) {
        let error = eventfull_module_host::relay_main(args);
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    eventfull_export_program::run(module())
}
