//! The commands as a language needs them: their names, and not their types.
//!
//! A script's process gets these instead of a [Table], which holds the whole models of the API and of each device.

use crate::table::{CommandKind, Table, pattern_of};
use std::collections::{BTreeMap, BTreeSet};

/// What a command is called with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callable {
    /// What it is.
    pub kind: CommandKind,
    /// The names of its arguments, in order.
    pub args: Vec<String>,
}

/// The names of all commands and areas, each index of a path as `[*]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Names {
    commands: BTreeMap<String, Callable>,
    areas: BTreeSet<String>,
}

impl Names {
    /// The names of `table`.
    #[must_use]
    pub fn of(table: &Table) -> Self {
        let callable = |command: &crate::Command| Callable {
            kind: command.kind,
            args: command.args().into_iter().map(str::to_owned).collect(),
        };
        Self {
            commands: table.iter().map(|command| (command.path.clone(), callable(command))).collect(),
            areas: table.areas().map(str::to_owned).collect(),
        }
    }

    /// Adds the command at `path`.
    pub fn add_command(&mut self, path: String, command: Callable) {
        self.commands.insert(path, command);
    }

    /// Adds the area at `path`.
    pub fn add_area(&mut self, path: String) {
        self.areas.insert(path);
    }

    /// The command `path` names, with any index.
    #[must_use]
    pub fn command(&self, path: &str) -> Option<&Callable> {
        let (pattern, _) = pattern_of(path)?;
        self.commands.get(&pattern)
    }

    /// Whether `path` is an area, a device or an element of an array of areas, which has commands below it.
    #[must_use]
    pub fn is_area(&self, path: &str) -> bool {
        pattern_of(path).is_some_and(|(pattern, _)| self.areas.contains(&pattern))
    }

    /// Every command with its path, by path.
    pub fn commands(&self) -> impl Iterator<Item = (&str, &Callable)> {
        self.commands.iter().map(|(path, command)| (path.as_str(), command))
    }

    /// The path of every area, by path.
    pub fn areas(&self) -> impl Iterator<Item = &str> {
        self.areas.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_those_of_the_table() {
        let table = crate::fake_table();
        let names = Names::of(&table);
        assert_eq!(names.commands().count(), table.iter().count(), "each command");
        for command in table.iter() {
            let named = names.command(&command.path).expect("each path is known");
            assert_eq!((named.kind, named.args.len()), (command.kind, command.args().len()), "{}", command.path);
        }
        assert!(names.is_area("session") && names.command("session").is_none(), "an area is no command");
        assert!(!names.is_area("session.nothing"));
    }
}
