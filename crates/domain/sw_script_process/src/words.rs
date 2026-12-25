//! The names, limits, commands and faults of a script as the messages carry them, and back.

use crate::convert::{Garbled, TooLarge, flat, flat_list, flat_map, value};
use sw_api_types::{PATH_MAX, SessionTime};
use sw_link::script::{
    ARGS_MAX, ArgumentsOwned, BadScriptOwned, Badness, NAMES_MAX, NameKind, NameOwned, NamesOwned, OpOwned, ScriptLimits, WHY_MAX, Within,
};
use sw_script::{Args, Call, Callable, CommandKind, Fault, FaultKind, Limits, Names, Op, Value};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// `text`, cut to `MAX` bytes at a character.
pub(crate) fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let short = &text[..text.floor_char_boundary(MAX)];
    MaxLen::new(short.to_owned()).unwrap_or_else(|_| unreachable!("it was cut to the length"))
}

/// The commands for a message. One whose path or arguments no message holds is left out: no call could name it.
pub(crate) fn names(names: &Names) -> NamesOwned {
    let command = |(path, command): (&str, &Callable)| {
        let kind = match command.kind {
            CommandKind::Method => NameKind::Method,
            CommandKind::Property => NameKind::Property,
            CommandKind::Stream => NameKind::Stream,
            CommandKind::Sink => NameKind::Sink,
            CommandKind::Array => NameKind::Array,
        };
        name(path, kind, command.args.clone())
    };
    let areas = names.areas().filter_map(|path| name(path, NameKind::Area, Vec::new()));
    let all = names.commands().filter_map(command).chain(areas).take(NAMES_MAX).collect();
    NamesOwned {
        names: MaxLen::new(all).unwrap_or_else(|_| unreachable!("no more were taken")),
    }
}

fn name(path: &str, kind: NameKind, args: Vec<String>) -> Option<NameOwned> {
    Some(NameOwned {
        path: MaxLen::new(path.to_owned()).ok()?,
        kind,
        args: MaxLen::<_, ARGS_MAX>::new(args).ok()?,
    })
}

/// The commands of a message; one of an unknown kind is left out.
pub(crate) fn read_names(names: NamesOwned) -> Names {
    let mut read = Names::default();
    for name in names.names.into_inner() {
        let kind = match name.kind {
            NameKind::Method => CommandKind::Method,
            NameKind::Property => CommandKind::Property,
            NameKind::Stream => CommandKind::Stream,
            NameKind::Sink => CommandKind::Sink,
            NameKind::Array => CommandKind::Array,
            NameKind::Area => {
                read.add_area(name.path.into_inner());
                continue;
            }
            NameKind::Unknown(_) => continue,
        };
        read.add_command(name.path.into_inner(), Callable { kind, args: name.args.into_inner() });
    }
    read
}

pub(crate) fn limits(limits: &Limits) -> ScriptLimits {
    ScriptLimits {
        steps_max: limits.steps_max,
        calls_max: limits.calls_max,
        text_max: limits.text_max,
        list_max: limits.list_max,
        map_max: limits.map_max,
        variables_max: limits.variables_max,
        functions_max: limits.functions_max,
        nesting_max: limits.nesting_max,
        memory_max: limits.memory_max,
    }
}

/// The limits of a message; the app itself keeps those that are not in it.
pub(crate) fn read_limits(limits: ScriptLimits) -> Limits {
    Limits {
        steps_max: limits.steps_max,
        calls_max: limits.calls_max,
        text_max: limits.text_max,
        list_max: limits.list_max,
        map_max: limits.map_max,
        variables_max: limits.variables_max,
        functions_max: limits.functions_max,
        nesting_max: limits.nesting_max,
        memory_max: limits.memory_max,
        ..Limits::default()
    }
}

pub(crate) fn fault(fault: &Fault) -> BadScriptOwned {
    BadScriptOwned {
        kind: match fault.kind {
            FaultKind::Stopped => Badness::Stopped,
            FaultKind::Limit => Badness::Limit,
            // the process tells of itself, so it did not die
            FaultKind::Script | FaultKind::Died => Badness::Script,
        },
        at: fault.at,
        why: cut::<WHY_MAX>(&fault.message),
    }
}

pub(crate) fn read_fault(fault: BadScriptOwned) -> Fault {
    Fault {
        kind: match fault.kind {
            Badness::Stopped => FaultKind::Stopped,
            Badness::Limit => FaultKind::Limit,
            Badness::Script | Badness::Unknown(_) => FaultKind::Script,
        },
        at: fault.at,
        message: fault.why.into_inner(),
    }
}

/// `path` for a message; the error is for the script.
pub(crate) fn path(path: &str) -> Result<MaxLen<String, PATH_MAX>, String> {
    MaxLen::new(path.to_owned()).ok().ok_or_else(|| format!("a path has at most {PATH_MAX} bytes"))
}

pub(crate) fn args(args: &Args) -> Result<ArgumentsOwned, TooLarge> {
    Ok(match args {
        Args::None => ArgumentsOwned::None,
        Args::Positional(values) => ArgumentsOwned::Positional { values: flat_list(values)? },
        Args::Named(values) => ArgumentsOwned::Named { values: flat_map(values)? },
    })
}

pub(crate) fn read_args(args: ArgumentsOwned) -> Result<Args, Garbled> {
    match args {
        ArgumentsOwned::None => Ok(Args::None),
        ArgumentsOwned::Positional { values } => list(value(values)?).map(Args::Positional),
        ArgumentsOwned::Named { values } => match value(values)? {
            Value::Map(values) => Ok(Args::Named(values)),
            _ => Err(Garbled("arguments by name are no map")),
        },
        ArgumentsOwned::Unknown(_) => Err(Garbled("arguments are of an unknown kind")),
    }
}

fn list(value: Value) -> Result<Vec<Value>, Garbled> {
    match value {
        Value::List(values) => Ok(values),
        _ => Err(Garbled("what is to be a list is none")),
    }
}

pub(crate) fn op(op: &Op) -> Result<OpOwned, TooLarge> {
    Ok(match op {
        Op::Call(given) => OpOwned::Call { args: args(given)? },
        Op::Read => OpOwned::Read,
        Op::Write(value) => OpOwned::Write { value: flat(value)? },
        Op::Send(items) => OpOwned::Send { items: flat_list(items)? },
    })
}

pub(crate) fn read_call(path: MaxLen<String, PATH_MAX>, op: OpOwned) -> Result<Call, Garbled> {
    let op = match op {
        OpOwned::Call { args } => Op::Call(read_args(args)?),
        OpOwned::Read => Op::Read,
        OpOwned::Write { value: written } => Op::Write(value(written)?),
        OpOwned::Send { items } => Op::Send(list(value(items)?)?),
        OpOwned::Unknown(_) => return Err(Garbled("a command does something unknown")),
    };
    Ok(Call { path: path.into_inner(), op })
}

/// `at` for a message.
pub(crate) fn nanos(at: SessionTime) -> Nanos<i64> {
    Nanos::new(at.raw())
}

pub(crate) fn within((from, to): (SessionTime, SessionTime)) -> Within {
    Within { from: nanos(from), to: nanos(to) }
}

pub(crate) fn read_within(within: Within) -> (SessionTime, SessionTime) {
    (SessionTime::new(within.from), SessionTime::new(within.to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_survive_the_way_there_and_back_but_for_one_too_long() {
        let callable = |args: usize| Callable {
            kind: CommandKind::Method,
            args: (0..args).map(|nth| format!("a{nth}")).collect(),
        };
        let mut all = Names::default();
        all.add_area("session".to_owned());
        all.add_command("session.undo".to_owned(), callable(2));
        let known = all.clone();
        all.add_command("x".repeat(PATH_MAX + 1), callable(0));
        all.add_command("session.much".to_owned(), callable(ARGS_MAX + 1));
        assert_eq!(read_names(names(&all)), known);
    }

    #[test]
    fn a_text_is_cut_at_a_character() {
        assert_eq!(cut::<3>("aää").into_inner(), "aä");
        assert_eq!(cut::<3>("ab").into_inner(), "ab");
    }
}
