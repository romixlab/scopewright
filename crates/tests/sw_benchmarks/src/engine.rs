//! The script `demo data` run by itself (SCR-13), each part against a host that answers at once: what the language takes.
//!
//! It is told in processor time of the script's thread, which other work on the PC hardly changes.

use crate::demo::{OPENS, millis};
use std::fmt::Write as _;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::SessionTime;
use sw_script::shipped::DEMO_DATA;
use sw_script::{Args, Call, Go, Host, HostError, Language as _, Limits, Names, Next, Steps, StreamId, Value, fake_table};
use sw_script_api::{RunProgress, TextPlace};
use sw_script_rhai::Rhai;
use ww_si::Nanos;

/// The parts of the script, as its text names them.
const PARTS: [&str; 4] = ["bits", "sound", "pwm", "can"];
/// The most tracks a part makes.
const TRACKS: usize = 4;

/// A host that takes every call and keeps nothing.
struct Mute(Arc<Names>);

impl Host for Mute {
    fn names(&self) -> Arc<Names> {
        self.0.clone()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let is_making = call.path.starts_with("capture.create");
        Ok(if is_making {
            Value::List(vec![Value::Unit; TRACKS])
        } else {
            Value::Unit
        })
    }

    fn open(&self, _path: &str, _args: &Args) -> Result<StreamId, HostError> {
        Err(HostError::Stopped)
    }

    fn next(&self, _stream: StreamId, _until: Option<SessionTime>) -> Result<Next, HostError> {
        Ok(Next::Ended)
    }

    fn close(&self, _stream: StreamId) {}

    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn sleep_until(&self, _at: SessionTime) -> Result<(), HostError> {
        Ok(())
    }

    fn print(&self, _text: &str) {}

    fn progress(&self, _progress: RunProgress) {}

    fn at(&self, _place: TextPlace) {}

    fn ending(&self) {}

    fn step(&self, _steps: Steps) -> Go {
        Go::On
    }
}

/// The processor time of this thread so far, from what Linux keeps of it.
fn spent() -> Option<Duration> {
    let told = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    told.split(' ').next()?.parse().ok().map(Duration::from_nanos)
}

/// The text of the file `path`; an error names it.
fn read(path: &str) -> io::Result<String> {
    std::fs::read_to_string(path).map_err(|error| io::Error::new(error.kind(), format!("{path} does not read: {error}")))
}

/// The table: the shortest of some runs of each part of the shipped script, or of the one whose text is in the files
/// `paths`, one after the other.
///
/// # Errors
///
/// When one of these files does not read.
pub(crate) fn run(paths: &[&str]) -> io::Result<String> {
    let text = if paths.is_empty() {
        DEMO_DATA.text.to_owned()
    } else {
        paths.iter().map(|path| read(path)).collect::<io::Result<String>>()?
    };
    let host: Arc<dyn Host> = Arc::new(Mute(Arc::new(Names::of(&fake_table()))));
    let mut table = "| Part of the demo's data | The script by itself |\n|---|---:|\n".to_owned();
    for part in PARTS {
        let lines = text.lines().map(|line| {
            let line = if line.starts_with("let parts") {
                format!("let parts = [\"{part}\"];")
            } else {
                line.to_owned()
            };
            line + "\n"
        });
        let text: String = lines.collect();
        let took = (0..OPENS).filter_map(|_| {
            let from = spent()?;
            Rhai.run(&text, &host, &Limits::default()).expect("the script ends");
            Some(spent()?.saturating_sub(from))
        });
        let took = took.min().map_or_else(|| "not told on this system".to_owned(), millis);
        writeln!(table, "| {part} | {took} |").expect("a string");
    }
    Ok(table)
}
