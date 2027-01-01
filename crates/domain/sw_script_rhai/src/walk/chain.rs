//! Chains of names, indices and calls: `pw0.uart[1].send(data)`.

use super::held::Held;
use super::scan::{Scan, THIS};
use super::words::is_reading;
use super::written::written;
use crate::waits::WAIT_ERROR;
use rhai::{ASTFlags, Expr, FnCallExpr, INT, Position};
use sw_api_types::Effects;
use sw_script::check::args::{wrong_args, wrong_write};
use sw_script::table::ANY_INDEX;
use sw_script::{Command, CommandKind};

/// One link of a chain.
pub enum Link<'e> {
    /// `.name`
    Name(&'e str, Position),
    /// `.name(..)`
    Call(&'e FnCallExpr, Position),
    /// `[index]`
    Index(&'e Expr),
}

/// A value written to the end of a chain.
#[derive(Clone, Copy)]
pub struct Write<'e> {
    /// What it may be.
    pub held: &'e Held,
    /// The value itself; `None` when it is not all that is written, as with `+=`.
    pub value: Option<&'e Expr>,
}

/// Where in a chain a link stands.
pub struct Step<'e> {
    /// Whether the chain names its path from the app's own name on, so a name that is not there is an error.
    is_certain: bool,
    /// The variable the chain starts at.
    pub owner: Option<&'e str>,
    after: &'e [Link<'e>],
    write: Option<Write<'e>>,
}

/// The start of the chain `expr` and its links.
fn links(expr: &Expr) -> (&Expr, Vec<Link<'_>>) {
    let start = match expr {
        Expr::Dot(first, ..) | Expr::Index(first, ..) => &first.lhs,
        other => return (other, Vec::new()),
    };
    let mut links = Vec::new();
    let mut rest = Some(expr);
    while let Some((link, after)) = rest.and_then(link) {
        links.push(link);
        rest = after;
    }
    (start, links)
}

/// The first link of `rest`, and what follows it.
fn link(rest: &Expr) -> Option<(Link<'_>, Option<&Expr>)> {
    let (both, ends) = match rest {
        Expr::Dot(both, ..) => (both, false),
        // an index that ends its chain may be a chain of its own
        Expr::Index(both, flags, _) => (both, flags.contains(ASTFlags::BREAK)),
        _ => return None,
    };
    let (this, after) = match &both.rhs {
        Expr::Dot(next, ..) | Expr::Index(next, ..) if !ends => (&next.lhs, Some(&both.rhs)),
        this => (this, None),
    };
    let link = match this {
        _ if matches!(rest, Expr::Index(..)) => Link::Index(this),
        Expr::Property(name, at) => Link::Name(&name.2, *at),
        Expr::MethodCall(call, at) => Link::Call(call, *at),
        // a chain holds nothing else after a dot
        _ => return None,
    };
    Some((link, after))
}

/// A value that is no part of the API: what a command answers, and what a property holds.
pub fn data() -> Held {
    let mut data = Held::text();
    data.has_text = true;
    data
}

/// The area the devices are in.
const DEVICES: &str = "devices";

impl Scan<'_> {
    /// Looks at the chain `expr`, whose end is set to `write` when that is given. Gives what it may be.
    pub fn chain(&mut self, expr: &Expr, write: Option<Write<'_>>) -> Held {
        let (start, links) = links(expr);
        let (owner, is_certain) = match start {
            Expr::Variable(name, _, at) => self.start(&name.1, name.0.is_some(), *at),
            Expr::ThisPtr(_) => (Some(THIS), false),
            _ => (None, false),
        };
        let mut held = match start {
            Expr::Variable(name, _, at) => {
                let calls = links.iter().any(|link| matches!(link, Link::Call(..)));
                self.variable(&name.1, name.0.is_some(), *at, write.is_none() && !calls)
            }
            start => self.expr(start),
        };
        let mut is_certain = is_certain;
        for (index, link) in links.iter().enumerate() {
            let step = Step { is_certain, owner, after: &links[index + 1..], write };
            held = match link {
                Link::Name(name, at) => self.name(&held, name, *at, &step),
                Link::Index(index) => self.index(&held, index, &step),
                Link::Call(call, at) => {
                    is_certain = false;
                    self.method(&held, call, *at, &step)
                }
            };
        }
        if let Some(write) = write {
            self.end_set(links.last(), write, owner);
        }
        held
    }

    /// The variable `name` at the start of a chain, when it may be one, and whether the name is the app's for sure.
    fn start<'e>(&mut self, name: &'e str, is_found: bool, at: Position) -> (Option<&'e str>, bool) {
        let meaning = self.meaning(name, is_found);
        let is_app = self.app(name).is_some();
        if is_app && self.is_program && meaning.is_function && !meaning.is_own {
            self.warning(at, format!("`{name}` is a function of this script, so `{name}.` does not reach the app"));
        }
        // a name nothing has holds nothing the text gives it
        (Some(name).filter(|_| meaning.is_own), is_app && meaning.is_only_free())
    }

    /// The end of a chain, its link `last`, is set to `write`. The chain starts at the variable `owner`.
    fn end_set(&mut self, last: Option<&Link<'_>>, write: Write<'_>, owner: Option<&str>) {
        match last {
            Some(Link::Name(name, _)) => self.may_make(name),
            Some(Link::Index(Expr::StringConstant(name, _))) => self.may_make(name),
            _ => {}
        }
        if let Some(owner) = owner {
            self.assign(owner, &write.held.contained());
            self.change(owner);
        }
    }

    /// Whether the rest of a chain changes the value it goes on from.
    fn changes(&mut self, step: &Step<'_>) -> bool {
        self.spend(step.after.len());
        let is_change = |link: &Link<'_>| match link {
            Link::Call(call, _) => {
                !is_reading(&call.name)
                    || self.find(&call.name, call.args.len()).is_some()
                    || call.args.iter().any(|arg| self.changes_element(arg))
            }
            Link::Name(..) | Link::Index(_) => false,
        };
        step.write.is_some() || step.after.iter().any(is_change)
    }

    /// `.name` on `held`.
    fn name(&mut self, held: &Held, name: &str, at: Position, step: &Step<'_>) -> Held {
        self.spend(held.direct.len());
        let mut next = held.elements();
        for path in &held.direct {
            next.add(&self.below(path, name, at, step));
        }
        if held.is_unknown && self.is_property(name) {
            self.unnamed_value(at, step);
        }
        next
    }

    /// `name` below `path`.
    fn below(&mut self, path: &str, name: &str, at: Position, step: &Step<'_>) -> Held {
        let table = self.table;
        let here = format!("{path}.{name}");
        let Some(command) = table.command(&here) else {
            if table.is_area(&here) {
                return Held::node(here);
            }
            if path == DEVICES {
                self.missing_device(name, at, step);
            } else if step.is_certain {
                self.no_command(at, &here);
            }
            // what the text does with it is not named, and the list says so: the device may have it at the run
            return Held::unknown();
        };
        self.reached(command, here, at, step)
    }

    /// Notes that no device `name` is connected in `devices.name`; one may be at the run.
    fn missing_device(&mut self, name: &str, at: Position, step: &Step<'_>) {
        if step.after.is_empty() {
            self.unnamed(at);
        } else {
            self.unnamed_value(at, step);
        }
        self.warning(at, format!("no device with the name `{name}` is connected"));
    }

    /// The `command` at `here`, which the text names without calling it.
    fn reached(&mut self, command: &Command, here: String, at: Position, step: &Step<'_>) -> Held {
        if command.kind == CommandKind::Property {
            self.property(command, here, at, step);
            return data();
        }
        let is_named_later = match step.after.first() {
            Some(Link::Index(_)) => command.kind == CommandKind::Array,
            Some(Link::Call(call, _)) => matches!(call.name.as_str(), "open" | "send"),
            _ => false,
        };
        if !is_named_later {
            let effects = if command.kind == CommandKind::Array {
                Effects::READ
            } else {
                command.effects
            };
            self.named(at, here.clone(), effects);
        }
        Held::node(here)
    }

    /// The property `command` at `here`: a read, or a write when the chain changes it.
    fn property(&mut self, command: &Command, here: String, at: Position, step: &Step<'_>) {
        let effects = if self.changes(step) { command.effects } else { Effects::READ };
        self.named(at, here, effects);
        let value = step.write.and_then(|write| write.value).filter(|_| step.is_certain && step.after.is_empty());
        if self.is_noting()
            && let Some(wrong) = value.and_then(|value| wrong_write(command, &written(value), self.table))
        {
            self.error(at, wrong);
        }
    }

    /// `[index]` on `held`. A text as the index is a name.
    fn index(&mut self, held: &Held, index: &Expr, step: &Step<'_>) -> Held {
        let number = match index {
            Expr::StringConstant(name, at) => return self.name(held, name, *at, step),
            Expr::IntegerConstant(number, _) => Some(*number),
            other => {
                self.expr(other);
                None
            }
        };
        self.element(held, number, index.start_position(), step)
    }

    /// The element `number` of `held`, `None` for one known only at the run.
    fn element(&mut self, held: &Held, number: Option<INT>, at: Position, step: &Step<'_>) -> Held {
        self.spend(held.direct.len());
        let mut next = held.elements();
        for path in &held.direct {
            next.add(&self.element_of(path, number, at, step));
        }
        // an unknown list may be an array of properties: a write to its element is one of a property
        if held.is_unknown && (number.is_none() || self.changes(step)) {
            self.unnamed_value(at, step);
        }
        next
    }

    /// The element `number` of what is at `path`.
    fn element_of(&mut self, path: &str, number: Option<INT>, at: Position, step: &Step<'_>) -> Held {
        let table = self.table;
        let is_array = table.command(path).is_some_and(|command| command.kind == CommandKind::Array);
        let here = match number {
            Some(number) => format!("{path}[{number}]"),
            None if is_array => format!("{path}{ANY_INDEX}"),
            None => {
                // a name made at the run, as in `session[name]`
                self.unnamed(at);
                return Held::unknown();
            }
        };
        // an element of an array of properties, streams or sinks is a command, one of an array of areas is an area
        if let Some(command) = table.command(&here) {
            return self.reached(command, here, at, step);
        }
        if table.is_area(&here) {
            return Held::node(here);
        }
        if step.is_certain {
            self.no_command(at, &here);
        }
        if step.is_certain || is_array {
            // as for a name that is not there: what the text does with it is listed without a path
            Held::unknown()
        } else {
            // `path` may be in a list, and this an element of the list
            Held::node(here)
        }
    }

    /// Notes what may be a property the text does not name: a read, or a destructive write when the chain changes it.
    fn unnamed_value(&mut self, at: Position, step: &Step<'_>) {
        if self.changes(step) {
            self.unnamed(at);
        } else {
            self.unnamed_read(at);
        }
    }

    /// `.name(..)` on `held`.
    fn method(&mut self, held: &Held, call: &FnCallExpr, at: Position, step: &Step<'_>) -> Held {
        let args: Vec<Held> = call.args.iter().map(|arg| self.expr(arg)).collect();
        let own = self.find(&call.name, args.len());
        let left = self.commands(held, call, &call.args, at, step.is_certain);
        let mut is_command = held.is_only_paths() && left.direct.is_empty();
        // a variable with a path may hold a list or a map as well, whose function of this name keeps what it gets
        is_command &= step.is_certain || !(held.is_function || args.iter().any(Held::is_no_value));
        let mut next = self.answered(held, call, is_command);
        if let Some(index) = own {
            next.add(&self.call_own(index, &args, Some((held, step.owner))));
        }
        if held.is_function && !step.is_certain {
            next.add(&self.function_in(held, &args, step.owner));
        }
        if !is_command && own.is_none() {
            self.wait(held, &call.name, &call.args, at);
            self.of_table(held, &call.name, at);
            next.add(&self.native(call, at, Some(&left), &args, step.owner));
        }
        next
    }

    /// Notes the commands that `call` may call on `held` with `args`. When the chain `is_certain`, one that is not there is
    /// an error.
    ///
    /// Gives `held` without the paths that have the command: there the call is the command, so no function of the language
    /// gets those.
    pub fn commands(&mut self, held: &Held, call: &FnCallExpr, args: &[Expr], at: Position, is_certain: bool) -> Held {
        self.spend(held.direct.len());
        let mut left = held.clone();
        left.direct.retain(|path| !self.reach(path, call, args, at, is_certain));
        if is_certain && !is_reading(&call.name) && self.find(&call.name, args.len()).is_none() {
            for path in &left.direct {
                self.no_command(at, &format!("{path}.{}", call.name));
            }
        }
        if held.is_unknown && self.is_method(&call.name) {
            self.unnamed(at);
        }
        left
    }

    /// Notes the command that `call` calls on `path` with `args`, or that it opens or sends to. Gives whether there is
    /// one.
    fn reach(&mut self, path: &str, call: &FnCallExpr, args: &[Expr], at: Position, is_certain: bool) -> bool {
        let table = self.table;
        let here = format!("{path}.{}", call.name);
        if let Some(command) = table.command(&here) {
            self.named(at, here, command.effects);
            if is_certain && self.is_noting() {
                let given: Vec<_> = args.iter().map(written).collect();
                for wrong in wrong_args(command, &given, table) {
                    self.error(at, wrong);
                }
            }
            return true;
        }
        if here == WAIT_ERROR {
            self.wait_error(args, at, is_certain);
            return true;
        }
        if self.word_of_data(&here, args.len(), at, is_certain) {
            return true;
        }
        match table.command(path).filter(|_| matches!(call.name.as_str(), "open" | "send")) {
            Some(command) => {
                self.named(at, path.to_owned(), command.effects);
                true
            }
            None => false,
        }
    }
}
