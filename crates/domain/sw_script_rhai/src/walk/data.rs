//! The functions of the language over tables, `data.table(..)` and the ones beside it: no commands, but each is made of
//! some, which the list of a text names in its place.

use super::held::Held;
use super::scan::Scan;
use crate::data::{COLUMN, RUN_ON_EACH, RUN_RECIPE, TABLE, TABLES};
use rhai::Position;
use sw_script::check::args::wrong_count;

/// One of the functions.
struct Word {
    /// How a text calls it.
    path: &'static str,
    /// The arguments that must be there.
    takes: &'static [&'static str],
    /// How many more there may be.
    more: usize,
    /// The commands it is made of.
    calls: &'static [&'static str],
}

const WORDS: [Word; 5] = [
    Word {
        path: TABLE,
        takes: &["name", "columns"],
        more: 1,
        // its rows and its end come later, on the table it gives
        calls: &["data.create", "data.append", "data.finish"],
    },
    Word {
        path: COLUMN,
        takes: &["table", "name"],
        more: 0,
        calls: &["data.describe", "data.rows"],
    },
    Word { path: TABLES, takes: &[], more: 1, calls: &["data.list"] },
    Word {
        path: RUN_RECIPE,
        takes: &["recipe", "table", "path"],
        more: 1,
        // a stop of the script stops the recipe
        calls: &["data.recipes.run", "data.recipes.tried", "session.jobs.cancel"],
    },
    Word {
        path: RUN_ON_EACH,
        takes: &["recipe", "tables", "path"],
        more: 1,
        calls: &["data.recipes.run_each", "data.recipes.tried", "session.jobs.cancel"],
    },
];

/// Whether the function `name` of a table, or of the area, does more than read.
pub fn is_making(name: &str) -> bool {
    [TABLE, RUN_RECIPE, RUN_ON_EACH].iter().any(|path| path.rsplit('.').next() == Some(name)) || matches!(name, "row" | "plot")
}

impl Scan<'_> {
    /// Notes the commands of the function at `path`, called with `given` arguments; their count is checked when the call
    /// `is_certain`. Gives whether there is such a function.
    pub fn word_of_data(&mut self, path: &str, given: usize, at: Position, is_certain: bool) -> bool {
        let Some(word) = WORDS.iter().find(|word| word.path == path) else {
            return false;
        };
        word.calls.iter().for_each(|call| self.made_of(call, at));
        let least = word.takes.len();
        if is_certain
            && !(least..=least + word.more).contains(&given)
            && let Some(wrong) = wrong_count(path, word.takes, given)
        {
            self.error(at, wrong);
        }
        true
    }

    /// Notes what `name` called on `held` does when that is a table: to add and to finish were named where it was made.
    pub fn of_table(&mut self, held: &Held, name: &str, at: Position) {
        if held.is_unknown && is_making(name) {
            self.unnamed(at);
        }
        if !held.direct.is_empty() || !self.is_program {
            return;
        }
        match name {
            "plot" => self.made_of("data.plot", at),
            "column" => self.made_of("data.rows", at),
            _ => {}
        }
    }

    /// Notes the command at `path`, which something the text calls is made of.
    fn made_of(&mut self, path: &str, at: Position) {
        if let Some(effects) = self.table.command(path).map(|command| command.effects) {
            self.named(at, path.to_owned(), effects);
        }
    }
}
