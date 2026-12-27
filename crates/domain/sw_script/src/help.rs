//! What a person reads of a command: its docs, what it takes, what it does and a line that uses it.

pub mod shape;
mod tables;

use crate::help::shape::{Member, Shape, WRITTEN_VALUES_MAX, written};
use crate::table::{ANY_INDEX, Command, CommandKind, Table};
use crate::value::Value;
use serde_json::Value as Json;
use sw_api_types::Effects;
use ww_self::{ApiItemKindOwned, PropertyAccess};

/// The help of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    /// Its path.
    pub path: String,
    /// Its docs.
    pub docs: String,
    /// Its arguments, in order.
    pub arguments: Vec<Argument>,
    /// What a property holds, a stream gives or a sink takes, in words; empty for a method.
    pub value: String,
    /// Its effects.
    pub effects: Effects,
    /// Its effects in words: `writes to the device, loses data`.
    pub does: String,
    /// One line of a script that uses it. It starts with the path that was asked for, with 0 for each index left open.
    pub example: String,
}

/// One argument of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    /// Its name.
    pub name: String,
    /// What it takes, with its unit: `a quantity in V, from 0 V to 5 V`.
    pub takes: String,
    /// What it is for: the first sentence of its docs, empty without any.
    pub about: String,
    /// Whether it may be left out.
    pub is_optional: bool,
}

/// The wait for an error, which the language has and no model.
const WAIT_ERROR: &str = "session.wait_error";

/// The declaration of safe values, which only the language has.
pub(crate) const SAFE: &str = "safe";

/// The help of the command `path` names, whatever stands in its indices; `devices.` before a role may be left out.
#[must_use]
pub fn help(path: &str, table: &Table) -> Option<Help> {
    let rooted = table.rooted(path);
    let Some(command) = table.command(&rooted) else {
        return match rooted.as_str() {
            WAIT_ERROR => Some(wait_error()),
            SAFE => Some(safe()),
            other => tables::help(other),
        };
    };
    let docs: Vec<&str> = command.item.docs.iter().map(|line| line.strip_prefix(' ').unwrap_or(line)).collect();
    let takes = arguments_doc(command);
    let members = takes.as_ref().map(|doc| in_order(command, Shape::of(doc))).unwrap_or_default();
    let value = value_doc(command);
    Some(Help {
        path: command.path.clone(),
        docs: docs.join("\n"),
        arguments: members.iter().map(argument).collect(),
        value: value.as_ref().map(|doc| Shape::of(doc).words()).unwrap_or_default(),
        effects: command.effects,
        does: does(command),
        example: example(&table.spelled(path).replace(ANY_INDEX, "[0]"), command, &members, value.as_ref().map(Shape::of)),
    })
}

/// The help of the wait for an error, a function of the language that reads like a command.
fn wait_error() -> Help {
    let argument = |name: &str, takes: &str, about: &str| Argument {
        name: name.to_owned(),
        takes: takes.to_owned(),
        about: about.to_owned(),
        is_optional: false,
    };
    Help {
        path: WAIT_ERROR.to_owned(),
        docs: "Waits for the next error of a device, a source or a track, and gives it; () when none came within the time.".to_owned(),
        arguments: vec![
            argument("role", "a text", "The name of the device, the source or the track."),
            argument("at_most", "a quantity in s", "The longest wait."),
        ],
        value: String::new(),
        effects: Effects::READ,
        does: "changes nothing".to_owned(),
        example: format!("{WAIT_ERROR}(\"pw0\", q(\"1 s\"));"),
    }
}

/// The help of the declaration of safe values.
fn safe() -> Help {
    let docs = "Declares the values that are safe. When the script ends, fails, is stopped, hangs or dies, the app sets each \
                property that the script wrote to its value here, after `on_end`. It comes once, before anything else, with \
                its values written out. Nothing sets them when Scopewright or the PC dies.";
    Help {
        path: SAFE.to_owned(),
        docs: docs.to_owned(),
        arguments: vec![Argument {
            name: "values".to_owned(),
            takes: "a map of properties and values".to_owned(),
            about: "Each property by its path in quotes, with a value it takes.".to_owned(),
            is_optional: false,
        }],
        value: String::new(),
        effects: Effects::READ,
        does: "sets what the script wrote, when it ends".to_owned(),
        example: format!("{SAFE}(#{{ \"pw0.plug.vbus_mode\": \"ForceOff\" }});"),
    }
}

/// The schema of the arguments of `command`, an object by name; `None` for what takes none, or has a type no script
/// can write.
pub(crate) fn arguments_doc(command: &Command) -> Option<Json> {
    let params = command.params();
    if params.is_empty() {
        return None;
    }
    ww_json::schema::args_schema(params, &command.model).ok()
}

/// The schema of what a property holds, a stream gives or a sink takes; `None` for a method and an array.
pub(crate) fn value_doc(command: &Command) -> Option<Json> {
    if command.kind == CommandKind::Array {
        return None;
    }
    let ty = match &command.item.kind {
        ApiItemKindOwned::Property { ty, .. }
        | ApiItemKindOwned::Stream { ty, .. }
        | ApiItemKindOwned::FlowSink { ty, .. }
        | ApiItemKindOwned::StreamFn { ty, .. } => ty,
        _ => return None,
    };
    ww_json::schema::type_schema(ty, &command.model).ok()
}

/// Whether `command` is a property a script may write.
pub(crate) fn is_writable(command: &Command) -> bool {
    match &command.item.kind {
        ApiItemKindOwned::Property { access, .. } if command.kind == CommandKind::Property => {
            !matches!(access, PropertyAccess::Const | PropertyAccess::ReadOnly { .. })
        }
        _ => false,
    }
}

/// The arguments of `command` in its order, which `takes` need not keep.
pub(crate) fn in_order<'d>(command: &Command, takes: Shape<'d>) -> Vec<Member<'d>> {
    let members = takes.members();
    command
        .args()
        .iter()
        .filter_map(|name| members.iter().find(|member| member.name == *name).copied())
        .collect()
}

fn argument(member: &Member<'_>) -> Argument {
    Argument {
        name: member.name.to_owned(),
        takes: member.shape.words(),
        about: member.shape.about(),
        is_optional: !member.is_required,
    }
}

/// The line that uses `command`, written as `path`.
fn example(path: &str, command: &Command, arguments: &[Member<'_>], value: Option<Shape<'_>>) -> String {
    let value = || written(&value.map_or(Value::Unit, Shape::example));
    let is_call = matches!(command.item.kind, ApiItemKindOwned::Method { .. } | ApiItemKindOwned::StreamFn { .. });
    match command.kind {
        CommandKind::Property if is_writable(command) => format!("{path} = {};", value()),
        CommandKind::Property | CommandKind::Array => format!("{path};"),
        CommandKind::Sink => format!("{path}.send([{}]);", value()),
        CommandKind::Stream if !is_call => format!("{path}.open();"),
        CommandKind::Method | CommandKind::Stream => format!("{path}({});", given(arguments)),
    }
}

/// The arguments that must be given: in order, or by name when one before them may be left out.
fn given(arguments: &[Member<'_>]) -> String {
    let needed: Vec<_> = arguments.iter().filter(|argument| argument.is_required).collect();
    let is_in_order = arguments.iter().take(needed.len()).all(|argument| argument.is_required);
    // one limit for all of them
    let mut left = WRITTEN_VALUES_MAX;
    let examples = needed.iter().map(|argument| (argument.name.to_owned(), argument.shape.example_of(&mut left)));
    let examples: Vec<(String, Value)> = examples.collect();
    if is_in_order {
        examples.iter().map(|(_, value)| written(value)).collect::<Vec<_>>().join(", ")
    } else {
        written(&Value::Map(examples))
    }
}

/// What `command` does, in words.
fn does(command: &Command) -> String {
    let declared = command.item.effects();
    if command.kind != CommandKind::Array && declared.is_empty() {
        return "does not say what it does, so it counts as losing data".to_owned();
    }
    let edits = if command.is_of_device {
        "writes to the device"
    } else {
        "changes the session or the app"
    };
    let words = [
        (Effects::READ, "changes nothing"),
        (Effects::EDIT, edits),
        (Effects::PERSIST, "writes to storage that survives a restart"),
        (Effects::DESTRUCTIVE, "loses data"),
        (Effects::PERMANENT, "changes the hardware for good"),
        (Effects::OUTBOUND, "sends to the outside"),
        (Effects::ACTUATE, "switches power or outputs, or moves something"),
        (Effects::RESET, "restarts the device or drops its link"),
        (Effects::UNPROTECT, "weakens a protection"),
        (Effects::JOB, "starts work that goes on after the call"),
    ];
    let has_unknown = !declared.unknown().is_empty();
    let told = if has_unknown { declared } else { command.effects };
    let mut known: Vec<&str> = words.into_iter().filter(|(effect, _)| told.contains(*effect)).map(|(_, words)| words).collect();
    if has_unknown {
        known.push("does something this version does not know, so it counts as losing data");
    }
    known.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_table;

    fn told(path: &str) -> Help {
        help(path, &fake_table()).expect(path)
    }

    #[test]
    fn a_command_tells_its_arguments_and_what_it_does() {
        let new = told("session.new");
        let table = fake_table();
        let docs = &table.command("session.new").expect("a command").item.docs;
        assert!(docs.len() > 1, "more than a line");
        let said = docs.iter().map(|line| line.trim_start());
        assert!(new.docs.lines().map(str::trim_start).eq(said), "all of its docs: {}", new.docs);
        let [name] = &new.arguments[..] else {
            panic!("one argument: {new:?}")
        };
        assert_eq!((name.name.as_str(), name.takes.as_str()), ("name", "a text of at most 64 bytes"));
        assert!(name.is_optional, "it has a default");
        assert_eq!(new.does, "changes the session or the app");
        assert_eq!(told("session.list").does, "changes nothing");
        assert!(help("session.nothing", &fake_table()).is_none(), "no command, no help");
    }

    #[test]
    fn the_wait_for_an_error_has_help_too() {
        let wait = told("session.wait_error");
        assert_eq!(wait.example, r#"session.wait_error("pw0", q("1 s"));"#);
        assert_eq!(
            wait.arguments.iter().map(|argument| argument.name.as_str()).collect::<Vec<_>>(),
            ["role", "at_most"]
        );
        assert_eq!(wait.does, "changes nothing");
    }

    #[test]
    fn the_functions_over_tables_have_help_too() {
        let table = told("data.table");
        assert!(table.example.starts_with("let t = data.table(\"efficiency\", ["), "{}", table.example);
        assert!(table.effects.contains(Effects::EDIT), "{:?}", table.effects);
        assert!(table.arguments[2].is_optional, "the options may be left out");
        for path in ["data.column", "data.tables"] {
            assert_eq!(told(path).does, "changes nothing", "{path}");
        }
        assert!(told("data.run_recipe").docs.contains("waits"));
    }

    #[test]
    fn the_declaration_of_safe_values_has_help_too() {
        let safe = told("safe");
        assert_eq!(safe.example, r##"safe(#{ "pw0.plug.vbus_mode": "ForceOff" });"##);
        assert!(safe.docs.contains("Nothing sets them when Scopewright or the PC dies"), "{}", safe.docs);
    }

    #[test]
    fn an_argument_tells_its_unit() {
        let live = told("capture.live");
        let every = live.arguments.iter().find(|argument| argument.name == "every").expect("an argument");
        assert!(every.takes.starts_with("a quantity in ms"), "{every:?}");
    }

    #[test]
    fn a_role_and_an_index_may_be_written_as_in_a_script() {
        let mut table = fake_table();
        let model = table.iter().next().expect("a command").model.clone();
        table.add("devices.pw0.", &[7, 0], &model);
        let undo = help("pw0.session.history.undo", &table).expect("a command of the device");
        assert_eq!(undo.path, "devices.pw0.session.history.undo");
        assert!(undo.example.starts_with("pw0.session.history.undo("), "{}", undo.example);
        assert!(undo.does.starts_with("writes to the device"), "{}", undo.does);
    }

    #[test]
    fn every_example_gives_arguments_the_command_takes() {
        let table = fake_table();
        for command in table.iter() {
            let Some(doc) = arguments_doc(command) else {
                assert!(command.params().is_empty(), "{} has a type without a schema", command.path);
                continue;
            };
            let members = in_order(command, Shape::of(&doc));
            assert_eq!(members.len(), command.args().len(), "{}", command.path);
            let needed = members.iter().filter(|member| member.is_required);
            let given = Value::Map(needed.map(|member| (member.name.to_owned(), member.shape.example())).collect());
            let read = ww_json::Codec::new(&command.model).args_from_json(&given.to_json(), command.params());
            assert!(read.is_ok(), "{}: {}: {:?}", command.path, written(&given), read.err());
        }
    }

    #[test]
    fn arguments_are_named_when_one_before_them_may_be_left_out() {
        let doc = serde_json::json!({ "type": "object", "required": ["level"], "properties": {
            "channel": { "type": "integer" },
            "level": { "type": "string", "x-unit": "V" },
        } });
        let mut members = Shape::of(&doc).members();
        assert_eq!(given(&members), r#"#{ level: q("1 V") }"#);
        members.reverse();
        assert_eq!(given(&members), r#"q("1 V")"#, "the last ones are left out");
    }
}
