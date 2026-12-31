//! The check of a text: what it names, read from its syntax tree without running it.
//!
//! A chain of names from an area or a device names a command, also when a variable holds a part of it. A call the walk
//! cannot name counts as a destructive one: the person is told, and the gate asks when it comes.

mod calls;
mod chain;
mod data;
pub mod filter;
mod held;
mod safe;
mod scan;
mod smells;
mod text;
mod texts;
mod waits;
mod words;
mod written;

use crate::engine::{engine, place, read};
use crate::{analyse, decode, functions, look};
use scan::Scan;
use sw_script::{Checked, Limits, Noted, Table, check as checks};
use sw_script_api::{ScriptUse, Severity, TextPlace};
use text::Lines;

/// Checks `text` as `used_as` against `table`.
pub fn check(text: &str, used_as: ScriptUse, table: &Table) -> Checked {
    let mut checked = Checked::default();
    let ast = match read(&engine(&Limits::default()), text) {
        Ok(ast) => ast,
        Err(fault) => {
            checked.findings.push(error_at(fault.at, words::absent(fault.message)));
            return checked;
        }
    };
    let needed = match used_as {
        ScriptUse::Analysis => Some((analyse::ANALYSE, "an analysis has a function `analyse(input, settings)`")),
        ScriptUse::Decoder => Some((decode::FEED, decode::NO_FEED)),
        ScriptUse::Look => Some((look::SHOW, look::NO_SHOW)),
        _ => None,
    };
    if let Some((name, message)) = needed
        && !functions::names(&ast).iter().any(|function| function == name)
    {
        checked.findings.push(error_at(None, message.to_owned()));
    }
    let is_program = needed.is_none();
    let functions = text::functions(&ast);
    let lines = Lines::new(text);
    Scan::new(table, &functions, &lines, is_program).run(ast.statements(), &mut checked);
    let of_lists = texts::calls_no_text_has(ast.statements(), &functions);
    checked.findings.extend(of_lists.into_iter().map(|(at, wrong)| error_at(place(at), wrong)));
    safe::read(ast.statements(), &functions, is_program, &mut checked);
    if is_program {
        sw_script::safe::check(&mut checked, table);
        checks::left_on(&mut checked, table);
    }
    checked
}

fn error_at(at: Option<TextPlace>, message: String) -> Noted {
    Noted { severity: Severity::Error, at, message }
}

/// What is said of a variable with the name `name`, one of the app's. The app's name wins, so its value would be lost.
fn taken(name: &str) -> String {
    format!("`{name}` is a name of the app: give the variable another one")
}
