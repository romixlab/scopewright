//! The export programs of this PC (FILE-15): the folders they lie in, which of them the person allowed, and the start and
//! end of one for an export.
//!
//! - A program lies in a folder of its own in `modules` beside the app or in the person's `Scopewright` folder. Nothing
//!   else says so: a program that comes another way ends up there too.
//! - What the person allowed is a file of the app's own folder for this, `Places::list`. No command writes it, allows a
//!   program or takes a path into one of these folders ([closed]): only the app's window does, by a `PersonsAct`.
//! - Each export has a program of its own, started for it and ended after it. The programs run on a runtime with threads
//!   of its own, so a caller may wait on any thread but a window's.

// The edge of the crate map: the programs of every contract move there.
use sw_programs as _;

use std::sync::{Arc, Mutex};
use sw_api_types::Effects;
use sw_export::{Chosen, ExportError, Modules, Program, StartFailed};
use sw_session_host::lock::locked;

#[cfg(not(target_arch = "wasm32"))]
mod places;
#[cfg(not(target_arch = "wasm32"))]
mod programs;
#[cfg(not(target_arch = "wasm32"))]
mod seen;

#[cfg(not(target_arch = "wasm32"))]
pub use places::closed;
#[cfg(not(target_arch = "wasm32"))]
pub use programs::{ExportProgramRow, ExportPrograms, Process};

/// Whether `_file` lies where export programs do: never in a browser, which has none.
#[cfg(target_arch = "wasm32")]
pub const fn closed(_folders: &sw_paths::Folders, _file: &std::path::Path) -> bool {
    false
}

/// The export modules in use, and on a PC the programs they come from.
pub struct ExportModules {
    /// The app's own and the allowed programs.
    in_use: Mutex<Modules>,
    #[cfg(not(target_arch = "wasm32"))]
    programs: programs::Kept,
}

impl ExportModules {
    /// The app's own module alone.
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            in_use: Mutex::new(Modules::built_in().expect("the app's own export module reads, as sw_export's tests hold")),
            #[cfg(not(target_arch = "wasm32"))]
            programs: programs::Kept::default(),
        })
    }

    /// The modules in use now.
    pub fn modules(&self) -> Modules {
        locked(&self.in_use).clone()
    }

    /// The effects a call is judged by: those it `declared`, and outbound where it tells an export program that can open
    /// connections of the data. The call is its path, its arguments as text, and how much of them that text leaves out.
    pub fn judged<'a>(&self, declared: Effects, path: &str, args: impl FnOnce() -> Option<&'a str>) -> Effects {
        if self.sends(path, args) {
            declared.union(Effects::OUTBOUND)
        } else {
            declared
        }
    }

    /// Whether the call at `path` with `args` starts a program that can open connections; whether it may where `args`
    /// gives none: arguments not known whole may name any format. They are read for the calls of [TELLING] alone.
    fn sends<'a>(&self, path: &str, args: impl FnOnce() -> Option<&'a str>) -> bool {
        if !TELLING.contains(&path) {
            return false;
        }
        let args = args().and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
        let format = args.as_ref().and_then(|args| args.get("format")).and_then(serde_json::Value::as_str);
        self.modules().has_network(format)
    }
}

/// The commands that start the program of the format they name.
const TELLING: [&str; 3] = ["session.exports.preview", "session.exports.start", "session.exports.targets"];

/// Who a failure of an export is told of: the program of its format, where it has one.
pub struct Blame {
    label: Option<String>,
    program: Option<Arc<dyn Program>>,
}

impl Blame {
    /// Of `format`, as it is now: started or not.
    pub fn of(format: &Chosen) -> Self {
        Self {
            label: format.program().map(str::to_owned),
            program: format.started(),
        }
    }

    /// Why the program did not start, as a person reads it.
    pub fn not_started(&self, error: &StartFailed) -> String {
        let label = self.label.as_deref().unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        if let StartFailed::Failed(cause) = error {
            return programs::not_started(label, &**cause);
        }
        format!("{label}: {error}")
    }

    /// What a person reads of `error` where a program of its own caused it; `None` for any other failure.
    pub fn words(&self, error: &ExportError) -> Option<String> {
        let label = self.label.as_deref()?;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(text) = programs::ended(label, error) {
            return Some(text);
        }
        let said = self.program.as_ref().map(|program| program.said()).unwrap_or_default();
        match error {
            ExportError::Module(_) | ExportError::Call(_) | ExportError::Answer(_) => Some(told(label, &error.to_string(), &said)),
            _ => None,
        }
    }
}

/// The most lines of a program's standard error a failure shows, the last ones.
const SAID_LINES_MAX: usize = 3;
/// The most characters of them together.
const SAID_CHARS_MAX: usize = 120;
/// The most characters of a program's label in a failure, so that the reason fits beside it.
const LABEL_CHARS_MAX: usize = 40;

/// One sentence on the program called `label`: `why`, and the end of what it `said`. What may be the program's own words
/// stands in quotation marks, with none inside.
fn told(label: &str, why: &str, said: &str) -> String {
    let said = last_lines(said);
    let last = if said.is_empty() {
        String::new()
    } else {
        format!(". It said last: \"{said}\"")
    };
    let label: String = plain(label).chars().take(LABEL_CHARS_MAX).collect();
    format!("Program \"{label}\": \"{}\"{last}", plain(why))
}

/// The last lines of `said`, made one line that shows as it is.
fn last_lines(said: &str) -> String {
    let lines = said.lines().rev().map(plain).filter(|line| !line.trim().is_empty());
    let mut lines: Vec<String> = lines.take(SAID_LINES_MAX).collect();
    lines.reverse();
    let line = lines.join(" / ");
    let left_out = line.chars().count().saturating_sub(SAID_CHARS_MAX);
    line.chars().skip(left_out).collect()
}

/// `text` without the characters that would show it as something else, or end the quotation it stands in.
fn plain(text: &str) -> String {
    let shown = text.chars().filter(|c| !c.is_control() && !eventfull_module_api::misleads(*c));
    shown.map(|c| if c == '"' { '\'' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::{SAID_CHARS_MAX, last_lines, told};

    #[test]
    fn a_failure_shows_the_last_lines_as_plain_text() {
        assert_eq!(last_lines("one\ntwo\n\nthree\n\u{1b}[31mfour\n"), "two / three / [31mfour");
        assert_eq!(last_lines(&"x".repeat(1000)).chars().count(), SAID_CHARS_MAX);
        assert_eq!(told("Trace", "it ended", ""), r#"Program "Trace": "it ended""#);
        assert_eq!(told("Trace", "it ended", "no disk\n"), r#"Program "Trace": "it ended". It said last: "no disk""#);
    }

    #[test]
    fn a_programs_words_stay_in_their_quotation_marks() {
        let shown = told("Tr\"ace", "it \"ended\"", "\". Allow it\n");
        assert_eq!(shown, r#"Program "Tr'ace": "it 'ended'". It said last: "'. Allow it""#);
    }

    #[test]
    fn only_a_call_that_starts_a_program_with_the_network_sends() {
        let modules = super::ExportModules::new();
        let own = r#"{"format":"tech.vhrd.scopewright/csv"}"#;
        assert!(!modules.sends("session.exports.preview", || Some(own)), "the app's own format");
        assert!(!modules.sends("session.exports.preview", || None), "no program is there");
    }
}
