//! The functions of the language by what they do with a value, and what a script may not write.

/// Functions that give back no path, keep none, and leave their values as they are.
const PLAIN: [&str; 59] = [
    "abs",
    "ceiling",
    "contains",
    "debug",
    "ends_with",
    "evenly",
    "exp",
    "fill_outline",
    "floor",
    "is_def_fn",
    "is_def_var",
    "is_empty",
    "is_even",
    "is_nan",
    "is_odd",
    "is_shared",
    "is_zero",
    "len",
    "ln",
    "log",
    "low_pass",
    "nearest_points",
    "next",
    "next_column",
    "noise",
    "now",
    "on_end",
    "open",
    "parse_float",
    "parse_int",
    "points_along",
    "print",
    "progress",
    "pulse_width",
    "q",
    "random",
    "round",
    "safe",
    "scaled",
    "send",
    "sign",
    "sleep",
    "sleep_until",
    "sqrt",
    "starts_with",
    "straight_between",
    "sub_string",
    "to_binary",
    "to_debug",
    "to_float",
    "to_hex",
    "to_int",
    "to_lower",
    "to_octal",
    "to_string",
    "to_upper",
    "type_of",
    "value",
    "xor",
];

/// More functions that leave the value before their dot as it is; they may give back a part of it.
const READING: [&str; 25] = [
    "all",
    "bytes",
    "cells",
    "chars",
    "extract",
    "filter",
    "find",
    "find_map",
    "for_each",
    "get",
    "index_of",
    "keys",
    "map",
    "max",
    "mean",
    "min",
    "reduce",
    "reduce_rev",
    "rows_of",
    "some",
    "split",
    "split_rev",
    "to_array",
    "to_json",
    "values",
];

/// Functions that change their first argument in its place.
const CHANGING: [&str; 28] = [
    "append",
    "chop",
    "clear",
    "crop",
    "dedup",
    "drain",
    "fill_with",
    "insert",
    "make_lower",
    "make_upper",
    "mixin",
    "pad",
    "pop",
    "push",
    "remove",
    "replace",
    "retain",
    "reverse",
    "set",
    "shift",
    "sort",
    "sort_by",
    "sort_desc",
    "splice",
    "take",
    "take_lines",
    "take_until",
    "truncate",
];

/// Functions of a list that also take a function by its name in a text.
const BY_NAME: [&str; 11] = [
    "all",
    "dedup",
    "drain",
    "filter",
    "index_of",
    "map",
    "reduce",
    "reduce_rev",
    "retain",
    "some",
    "sort",
];

/// Functions that give what makes one block after the other, each with its `next`.
const MAKING_BLOCKS: [&str; 4] = ["low_pass", "noise", "pulse_width", "random"];

/// Words a script may not use, each with why.
const ABSENT: [(&str, &str); 4] = [
    ("import", "a script is one text"),
    ("export", "a script is one text"),
    ("eval", "a script runs only the text that was checked"),
    ("call", "a function has another name, and `f.call()` calls the one in a variable"),
];

/// Whether the function `name` neither gives back, nor keeps, nor changes a value it gets.
pub fn is_plain(name: &str) -> bool {
    PLAIN.contains(&name)
}

/// Whether the function `name` leaves the value before its dot as it is.
pub fn is_reading(name: &str) -> bool {
    is_plain(name) || READING.contains(&name)
}

/// Whether the function `name` changes its first argument in its place.
pub fn is_changing(name: &str) -> bool {
    CHANGING.contains(&name)
}

/// Whether the function `name` takes another one by its name in a text.
pub fn takes_a_name(name: &str) -> bool {
    BY_NAME.contains(&name)
}

/// Whether the function `name` gives what makes one block after the other.
pub fn makes_blocks(name: &str) -> bool {
    MAKING_BLOCKS.contains(&name)
}

/// The error `said` by the parser, in the words of the app when it is about a word a script may not use.
pub fn absent(said: String) -> String {
    let word = ABSENT.iter().find(|(word, _)| said.contains(&format!("'{word}'")));
    word.map_or(said, |(word, why)| format!("`{word}` is not there: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_is_not_there_is_told_in_the_words_of_the_app() {
        assert!(absent("'import' is a reserved keyword".to_owned()).starts_with("`import` is not there"));
        assert_eq!(absent("Unexpected ';'".to_owned()), "Unexpected ';'", "another error stays as it is");
    }

    #[test]
    fn no_function_is_both_reading_and_changing() {
        let both: Vec<_> = CHANGING.iter().filter(|name| is_reading(name)).collect();
        assert!(both.is_empty(), "{both:?}");
    }
}
