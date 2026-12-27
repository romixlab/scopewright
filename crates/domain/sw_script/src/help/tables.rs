//! The help of the functions over tables, which the language has beside the commands of `data`.

use super::{Argument, Help};
use sw_api_types::Effects;

/// What one function takes: a name, what of, what it means, and whether it may be left out.
type Takes = (&'static str, &'static str, &'static str, bool);

/// The help of one function.
struct Word {
    path: &'static str,
    docs: &'static str,
    takes: &'static [Takes],
    value: &'static str,
    example: &'static str,
}

/// How a table is named.
const TABLE: Takes = ("table", "a text", "Its name, `efficiency` for `data/efficiency`, or what `data.table` gave.", false);

const MAKING: [Word; 2] = [
    Word {
        path: "data.table",
        docs: "Makes a table of the project and gives it. `t.row(..)` adds a row, `t.rows(list)` many, `t.plot()` opens a plot, and \
               `t.finish()` ends it; else the end of the script does, also after an error or a stop.",
        takes: &[
            (
                "name",
                "a text",
                "Where it lies: `efficiency` is `data/efficiency`, `buck/efficiency` is in a folder.",
                false,
            ),
            ("columns", "a list of maps", "Each with a `name`, and any of `unit`, `kind` and `role`.", false),
            ("options", "a map", "Any of `conditions`, `note` and `replace`.", true),
        ],
        value: "a table",
        example: "let t = data.table(\"efficiency\", [#{ name: \"load\", unit: \"A\" }, #{ name: \"efficiency\", unit: \"%\" }]);",
    },
    Word {
        path: "data.run_recipe",
        docs: "Runs a recipe on a table, waits for its end, and gives the paths of what it made, the result first. A stop of the \
               script stops it.",
        takes: &[
            ("recipe", "a text or a map", "Where the recipe is kept, or the recipe itself.", false),
            TABLE,
            ("path", "a text", "Where the result goes.", false),
            ("options", "a map", "Any of `note` and `replace`.", true),
        ],
        value: "a list of paths",
        example: "let made = data.run_recipe(\"smooth-and-fit\", \"efficiency\", \"efficiency-fit\");",
    },
];

const READING: [Word; 2] = [
    Word {
        path: "data.column",
        docs: "Reads a column of a table: quantities in its unit, plain numbers without one, () for a missing cell.",
        takes: &[TABLE, ("name", "a text", "The name of the column.", false)],
        value: "a list",
        example: "let loads = data.column(\"efficiency\", \"load\");",
    },
    Word {
        path: "data.tables",
        docs: "The paths of the tables of the project, by name.",
        takes: &[("folder", "a text", "Only those in this folder.", true)],
        value: "a list of paths",
        example: "for path in data.tables() { print(path); }",
    },
];

/// The help of the function at `path`; `None` when there is none.
pub(super) fn help(path: &str) -> Option<Help> {
    let of = |words: &'static [Word]| words.iter().find(|word| word.path == path);
    let (word, effects, does) = match (of(&MAKING), of(&READING)) {
        (Some(word), _) => (word, Effects::EDIT, "edits the project"),
        (None, Some(word)) => (word, Effects::READ, "changes nothing"),
        (None, None) => return None,
    };
    let argument = |&(name, takes, about, is_optional): &Takes| Argument {
        name: name.to_owned(),
        takes: takes.to_owned(),
        about: about.to_owned(),
        is_optional,
    };
    Some(Help {
        path: path.to_owned(),
        docs: word.docs.to_owned(),
        arguments: word.takes.iter().map(argument).collect(),
        value: word.value.to_owned(),
        effects,
        does: does.to_owned(),
        example: word.example.to_owned(),
    })
}
