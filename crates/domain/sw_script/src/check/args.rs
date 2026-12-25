//! The arguments and the values a text writes out, against what a command takes.
//!
//! It says only what is certainly wrong. A value the text computes, and a type this does not know, stay for the run.

use crate::check::as_written;
use crate::table::{Command, CommandKind, Table};
use std::sync::LazyLock;
use ww_quantity::{DynUnit, coded_of, fixed_of, parse_quantity, point_of, same_quantity, unit_of};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ArgumentOwned, FieldsOwned, TypeOwned};

/// How deep a written value is followed.
const DEPTH_MAX: usize = 8;

/// Each quantity a message names, by its unit's symbol.
const WORDS: [(&str, &str); 12] = [
    ("V", "a voltage"),
    ("A", "a current"),
    ("W", "a power"),
    ("Hz", "a frequency"),
    ("s", "a time"),
    ("Ω", "a resistance"),
    ("K", "a temperature"),
    ("J", "an energy"),
    ("F", "a capacitance"),
    ("H", "an inductance"),
    ("C", "a charge"),
    ("m", "a length"),
];

/// [WORDS] with their units; a symbol the app cannot read is left out.
static QUANTITIES: LazyLock<Vec<Quantity>> = LazyLock::new(|| {
    let read = |(symbol, word): &(&'static str, &'static str)| {
        let unit = parse_quantity(&format!("1 {symbol}"), None).ok()?.unit;
        Some(Quantity { symbol, word, unit })
    };
    WORDS.iter().filter_map(read).collect()
});

/// A quantity with a name.
struct Quantity {
    symbol: &'static str,
    word: &'static str,
    unit: DynUnit,
}

/// A value as a text writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// A number without a unit, as it is written.
    Number(String),
    /// A number with its unit, `q("3.3 V")`: what is between the quotes.
    Quantity(String),
    /// A map: each key with its value.
    Map(Vec<(String, Written)>),
    /// Anything else, also what is known only at the run.
    Other,
}

/// What is wrong with `given` as the arguments of `command`, one of `table`; empty when nothing is certainly wrong.
#[must_use]
pub fn wrong_args(command: &Command, given: &[Written], table: &Table) -> Vec<String> {
    let (ApiItemKindOwned::Method { args, .. } | ApiItemKindOwned::StreamFn { args, .. }) = &command.item.kind else {
        return Vec::new();
    };
    if args.iter().any(ArgumentOwned::is_flatten) {
        return Vec::new();
    }
    let path = as_written(&command.path, table);
    if let [Written::Map(entries)] = given
        && !entries.is_empty()
    {
        let is_whole =
            matches!(entries.as_slice(), [(key, value)] if is_whole(args, key, matches!(value, Written::Map(_)), &command.model));
        let is_arg = |key: &String| args.iter().any(|arg| arg.ident == *key);
        if !is_whole && entries.iter().all(|(key, _)| is_arg(key)) {
            return named(command, args, entries, &path);
        }
        let stray = entries.iter().find(|(key, _)| !is_arg(key));
        if let Some((key, _)) = stray.filter(|_| !args.first().is_some_and(|first| can_be_map(&first.ty, &command.model, 0))) {
            return vec![format!("`{path}` has no argument `{key}`: {}", takes(args))];
        }
    }
    if given.len() > args.len() {
        return vec![format!("too many arguments for `{path}`, {} given: {}", given.len(), takes(args))];
    }
    let mut wrong: Vec<_> = missing(args.iter().skip(given.len()))
        .map(|name| format!("too few arguments for `{path}`, `{name}` is missing: {}", takes(args)))
        .take(1)
        .collect();
    let values = args.iter().zip(given);
    wrong.extend(values.filter_map(|(arg, value)| wrong_value(&arg.ident, value, &arg.ty, &command.model, 0)));
    wrong
}

/// What is wrong with `value` written to the property `command`, one of `table`.
#[must_use]
pub fn wrong_write(command: &Command, value: &Written, table: &Table) -> Option<String> {
    match &command.item.kind {
        ApiItemKindOwned::Property { ty, .. } if command.kind == CommandKind::Property => {
            wrong_value(&as_written(&command.path, table), value, ty, &command.model, 0)
        }
        _ => None,
    }
}

/// What is wrong with the arguments `entries` gives by name to `command`, written `path`; each name is one of `args`.
fn named(command: &Command, args: &[ArgumentOwned], entries: &[(String, Written)], path: &str) -> Vec<String> {
    let given = |arg: &&ArgumentOwned| entries.iter().find(|(key, _)| *key == arg.ident).map(|(_, value)| value);
    let mut wrong: Vec<_> = missing(args.iter().filter(|arg| given(arg).is_none()))
        .map(|name| format!("too few arguments for `{path}`, `{name}` is missing: {}", takes(args)))
        .take(1)
        .collect();
    let values = args.iter().filter_map(|arg| Some((arg, given(&arg)?)));
    wrong.extend(values.filter_map(|(arg, value)| wrong_value(&arg.ident, value, &arg.ty, &command.model, 0)));
    wrong
}

/// The names of `left` a call may not leave out.
fn missing<'a>(left: impl Iterator<Item = &'a ArgumentOwned>) -> impl Iterator<Item = &'a str> {
    left.filter(|arg| arg.default().is_none() && !matches!(arg.ty, TypeOwned::Option { .. }))
        .map(|arg| arg.ident.as_str())
}

/// What a command with `args` takes, for a person.
fn takes(args: &[ArgumentOwned]) -> String {
    if args.is_empty() {
        return "it takes none".to_owned();
    }
    let names: Vec<_> = args.iter().map(|arg| arg.ident.as_str()).collect();
    takes_names(&names)
}

/// What something with the arguments `names` takes, for a person.
fn takes_names(names: &[&str]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
    format!("it takes {}", names.join(", "))
}

/// What is wrong with `given` arguments for the function `name` of a language, which takes each of `names`.
#[must_use]
pub fn wrong_count(name: &str, names: &[&str], given: usize) -> Option<String> {
    if given > names.len() {
        return Some(format!("too many arguments for `{name}`, {given} given: {}", takes_names(names)));
    }
    let missing = names.get(given)?;
    Some(format!("too few arguments for `{name}`, `{missing}` is missing: {}", takes_names(names)))
}

/// What is wrong with `value` as `name`, a time.
#[must_use]
pub fn wrong_time(name: &str, value: &Written) -> Option<String> {
    let time = QUANTITIES.iter().find(|quantity| quantity.symbol == "s")?;
    wrong_quantity(name, value, &time.unit, time.symbol)
}

/// Whether a map with only the key `key`, whose value is a map itself when `is_map`, is the one argument of `args` and
/// not that argument by its name. So `create_tracks(#{ tracks: [..] })` works: its argument `tracks` has a field
/// `tracks` of its own, which takes a list, while the argument takes a map.
pub(crate) fn is_whole(args: &[ArgumentOwned], key: &str, is_map: bool, model: &ApiBundleOwned) -> bool {
    let [arg] = args else { return false };
    if is_map || arg.is_flatten() || arg.ident != key {
        return false;
    }
    match arg.ty.get_in_line(model) {
        Ok(TypeOwned::Struct(item)) => match &item.fields {
            FieldsOwned::Named(fields) => fields.iter().any(|field| field.ident.as_deref() == Some(key)),
            _ => false,
        },
        _ => false,
    }
}

/// Whether a map can be a value of `ty`; also for a type the model does not hold.
fn can_be_map(ty: &TypeOwned, model: &ApiBundleOwned, depth: usize) -> bool {
    if depth >= DEPTH_MAX {
        return true;
    }
    match ty.get_in_line(model) {
        // a bound on the length changes nothing of what the value is
        Ok(TypeOwned::MaxLen { ty, .. } | TypeOwned::Box(ty) | TypeOwned::Option { some_ty: ty }) => can_be_map(ty, model, depth + 1),
        Ok(TypeOwned::Bool | TypeOwned::String | TypeOwned::NumericAny(_) | TypeOwned::Char) => false,
        Ok(ty) => quantity(ty, model).is_none(),
        Err(_) => true,
    }
}

/// The unit of the values of `ty` and how one is written, `mA` for a number of milliamperes, when it is a quantity and
/// not a point of a scale, as a time of day.
fn quantity(ty: &TypeOwned, model: &ApiBundleOwned) -> Option<(DynUnit, String)> {
    if point_of(ty, model).is_some() {
        return None;
    }
    if let Some(unit) = unit_of(ty, model) {
        let symbol = unit.symbol();
        return Some((unit, symbol));
    }
    let fixed = fixed_of(ty, model).or_else(|| coded_of(ty, model).map(|coded| coded.linear))?;
    // a scale without a prefix of its own is told as a factor, which nobody writes
    let symbol = Some(fixed.symbol())
        .filter(|symbol| !symbol.starts_with('·'))
        .unwrap_or_else(|| fixed.unit.symbol());
    Some((fixed.unit, symbol))
}

/// What is wrong with `value` as `name`, which has the type `ty`.
fn wrong_value(name: &str, value: &Written, ty: &TypeOwned, model: &ApiBundleOwned, depth: usize) -> Option<String> {
    if depth >= DEPTH_MAX || *value == Written::Other {
        return None;
    }
    let ty = ty.get_in_line(model).ok()?;
    if let TypeOwned::Option { some_ty } = ty {
        return wrong_value(name, value, some_ty, model, depth + 1);
    }
    if let Some((unit, symbol)) = quantity(ty, model) {
        return wrong_quantity(name, value, &unit, &symbol);
    }
    match (value, ty) {
        (Written::Map(entries), TypeOwned::Struct(item)) => wrong_fields(name, entries, &item.fields, model, depth),
        (Written::Map(entries), TypeOwned::Enum(item)) => {
            let [(key, value)] = entries.as_slice() else { return None };
            let Some(variant) = item.variants.iter().find(|variant| variant.ident == *key) else {
                let names: Vec<_> = item.variants.iter().map(|variant| format!("`{}`", variant.ident)).collect();
                return Some(format!("`{name}` has no variant `{key}`: it is one of {}", names.join(", ")));
            };
            match value {
                Written::Map(entries) => wrong_fields(key, entries, &variant.fields, model, depth),
                _ => None,
            }
        }
        _ => None,
    }
}

/// What is wrong with `entries` as the `fields` of `name`.
fn wrong_fields(name: &str, entries: &[(String, Written)], fields: &FieldsOwned, model: &ApiBundleOwned, depth: usize) -> Option<String> {
    let FieldsOwned::Named(fields) = fields else { return None };
    entries.iter().find_map(|(key, value)| {
        let field = fields.iter().find(|field| !field.is_flag() && field.ident.as_ref() == Some(key));
        let Some(field) = field else {
            let names = fields.iter().filter(|field| !field.is_flag()).filter_map(|field| field.ident.as_ref());
            let names: Vec<_> = names.map(|name| format!("`{name}`")).collect();
            return Some(format!("`{name}` has no `{key}`: it has {}", names.join(", ")));
        };
        wrong_value(key, value, &field.ty, model, depth + 1)
    })
}

/// What is wrong with `value` as `name`, a quantity in `unit` that is written with `symbol`.
fn wrong_quantity(name: &str, value: &Written, unit: &DynUnit, symbol: &str) -> Option<String> {
    let word = |unit: &DynUnit| QUANTITIES.iter().find(|quantity| same_quantity(&quantity.unit, unit));
    match value {
        Written::Number(number) => {
            // a count or a ratio is written without a unit
            let quantity = word(unit)?;
            Some(format!("`{name}` takes {}: write `q(\"{number} {symbol}\")`", quantity.word))
        }
        Written::Quantity(text) => {
            let given = parse_quantity(text, None).ok()?.unit;
            if same_quantity(&given, unit) {
                return None;
            }
            let (wanted, given) = (word(unit)?, word(&given)?);
            Some(format!("`{name}` takes {}, this is {}", wanted.word, given.word))
        }
        Written::Map(_) | Written::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// What is wrong with `given` for `command` of the app.
    fn wrong(command: &Command, given: &[Written]) -> Vec<String> {
        wrong_args(command, given, &crate::fake_table())
    }

    /// The app's `session.new(name)` with its argument called `level`, which may be left out when `is_optional`.
    fn one_argument(is_optional: bool) -> Command {
        let mut command = crate::fake_table().command("session.new").expect("the app has it").clone();
        let ApiItemKindOwned::Method { args, .. } = &mut Arc::make_mut(&mut command.item).kind else {
            panic!("`session.new` is a method")
        };
        args[0].ident = "level".to_owned();
        args[0].default = is_optional.then(|| "0".to_owned());
        command
    }

    fn number(number: &str) -> Written {
        Written::Number(number.to_owned())
    }

    fn unit(symbol: &str) -> DynUnit {
        parse_quantity(&format!("1 {symbol}"), None).expect("a unit of the app").unit
    }

    #[test]
    fn a_number_for_a_voltage_is_told_with_the_text_to_write() {
        let said = wrong_quantity("level", &number("3.3"), &unit("V"), "V");
        assert_eq!(said.as_deref(), Some("`level` takes a voltage: write `q(\"3.3 V\")`"));
    }

    #[test]
    fn a_number_is_told_with_the_prefix_of_its_type() {
        let table = crate::fake_table();
        let has_over = |command: &&Command| command.args().contains(&"over");
        let reading = table.iter().find(has_over).expect("`session.inputs.reading` has a time in ms");
        let given: Vec<_> = reading
            .args()
            .into_iter()
            .map(|arg| if arg == "over" { number("500") } else { Written::Other })
            .collect();
        let said = wrong(reading, &given);
        assert!(said.len() == 1 && said[0].contains("`q(\"500 ms\")`"), "500 s is 1000 times too much: {said:?}");
    }

    #[test]
    fn a_current_for_a_voltage_is_told_with_both() {
        let quantity = |text: &str| Written::Quantity(text.to_owned());
        let said = wrong_quantity("level", &quantity("5 mA"), &unit("V"), "V");
        assert_eq!(said.as_deref(), Some("`level` takes a voltage, this is a current"));
        assert_eq!(wrong_quantity("level", &quantity("3300 mV"), &unit("V"), "V"), None, "another prefix is right");
        assert_eq!(wrong_quantity("level", &quantity("no quantity"), &unit("V"), "V"), None, "the run says what it is");
    }

    #[test]
    fn every_quantity_of_the_messages_has_its_unit() {
        assert_eq!(QUANTITIES.len(), WORDS.len(), "each symbol is one the app reads");
    }

    #[test]
    fn too_many_and_too_few_arguments_are_told_apart() {
        let command = one_argument(false);
        assert!(wrong(&command, &[Written::Other]).is_empty(), "one is right");
        let many = wrong(&command, &[Written::Other, Written::Other]);
        assert!(many.len() == 1 && many[0].contains("too many arguments"), "{many:?}");
        let few = wrong(&command, &[]);
        assert!(few.len() == 1 && few[0].contains("too few arguments") && few[0].contains("`level`"), "{few:?}");
        assert!(wrong(&one_argument(true), &[]).is_empty(), "one with a default may be left out");
    }

    #[test]
    fn a_function_of_a_language_is_held_to_its_arguments() {
        assert_eq!(wrong_count("next", &["at_most"], 1), None, "one is right");
        let few = wrong_count("next", &["at_most"], 0).expect("one is missing");
        assert!(few.contains("too few") && few.contains("`at_most` is missing"), "{few}");
        let many = wrong_count("next", &["at_most"], 2).expect("one too many");
        assert!(many.contains("too many") && many.contains("2 given"), "{many}");
        let said = wrong_time("at_most", &number("5"));
        assert_eq!(said.as_deref(), Some("`at_most` takes a time: write `q(\"5 s\")`"));
        assert_eq!(wrong_time("at_most", &Written::Other), None, "the run knows it");
    }

    #[test]
    fn a_wrong_name_of_an_argument_is_named() {
        let map = |key: &str| [Written::Map(vec![(key.to_owned(), Written::Other)])];
        assert!(wrong(&one_argument(false), &map("level")).is_empty(), "the right name");
        let said = wrong(&one_argument(false), &map("leevl"));
        assert!(said.len() == 1 && said[0].contains("`leevl`") && said[0].contains("`level`"), "{said:?}");
    }

    #[test]
    fn a_map_with_the_one_field_named_as_its_argument_is_the_whole_argument() {
        let table = crate::fake_table();
        let create = table.command("capture.create_tracks").expect("the app has it");
        let given = |value: Written| [Written::Map(vec![("tracks".to_owned(), value)])];
        assert!(wrong(create, &given(Written::Other)).is_empty(), "a list, which is the field");
        let named = Written::Map(vec![("tape".to_owned(), Written::Other), ("tracks".to_owned(), Written::Other)]);
        assert!(wrong(create, &given(named)).is_empty(), "a map, which is the argument by its name");
        let stray = Written::Map(vec![("tapes".to_owned(), Written::Other)]);
        let said = wrong(create, &given(stray));
        assert!(said.len() == 1 && said[0].contains("`tapes`"), "{said:?}");
    }

    #[test]
    fn no_command_of_the_app_is_told_wrong_about_values_it_cannot_know() {
        let table = crate::fake_table();
        for command in table.iter() {
            let given = vec![Written::Other; command.args().len()];
            assert_eq!(wrong_args(command, &given, &table), Vec::<String>::new(), "{}", command.path);
        }
    }
}
