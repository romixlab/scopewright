//! Calls of the text's own functions and of the language's.

use super::chain::data;
use super::held::Held;
use super::scan::{Scan, THIS};
use super::waits::is_wait;
use super::words::{is_changing, is_plain, is_reading, takes_a_name};
use rhai::{Array, Dynamic, Expr, FnCallExpr, FnPtr, Map, Position};

/// The function that makes a value of another one, by its name.
const POINTER: &str = "Fn";
/// The function that ties captured variables to a closure.
const CURRY: &str = "curry";
/// How deep a constant is looked into.
const CONSTANT_DEPTH_MAX: usize = 16;

impl Scan<'_> {
    /// Notes each function that the constant `value` holds.
    pub fn constant(&mut self, value: &Dynamic, depth: usize) {
        if let Some(pointer) = value.read_lock::<FnPtr>() {
            self.point(pointer.fn_name());
        } else if depth >= CONSTANT_DEPTH_MAX {
            self.point_all();
        } else if let Some(values) = value.read_lock::<Array>() {
            values.iter().for_each(|value| self.constant(value, depth + 1));
        } else if let Some(values) = value.read_lock::<Map>() {
            values.values().for_each(|value| self.constant(value, depth + 1));
        }
    }

    /// Notes that a value may be the function `name`.
    pub fn point(&mut self, name: &str) {
        let functions = self.functions;
        for (index, function) in functions.iter().enumerate() {
            if function.name == name {
                let is_new = !std::mem::replace(&mut self.known[index].is_pointed, true);
                self.news(is_new);
            }
        }
    }

    /// Notes that a value may be any function.
    fn point_all(&mut self) {
        let is_new = self.known.iter().any(|known| !known.is_pointed);
        self.known.iter_mut().for_each(|known| known.is_pointed = true);
        self.news(is_new);
    }

    /// Looks at `call`, which is a statement of its own when `is_alone`. Gives what it may give back.
    pub fn call(&mut self, call: &FnCallExpr, at: Position, is_alone: bool) -> Held {
        if call.capture_parent_scope && !self.is_open {
            self.is_open = true;
            self.news(true);
        }
        if let (CURRY, [Expr::DynamicConstant(value, _), captured @ ..]) = (call.name.as_str(), call.args.as_slice()) {
            self.constant(value, 0);
            if let Some(pointer) = value.read_lock::<FnPtr>() {
                self.capture(pointer.fn_name(), captured);
            }
            return Held::default();
        }
        let args: Vec<Held> = call.args.iter().map(|arg| self.expr(arg)).collect();
        if call.op_token.is_some() {
            self.precedence(call, at);
            return args.iter().fold(Held::text(), |held, arg| held.or(&arg.mixed()));
        }
        let own = self.find(&call.name, args.len());
        self.copies(call, at, &own, is_alone);
        if own.is_empty() {
            return self.function(call, at, &args);
        }
        own.iter().fold(Held::default(), |held, index| held.or(&self.call_own(*index, &args, None)))
    }

    /// A closure shares the variables it captured with the text around it: each may hold what the other does.
    fn capture(&mut self, name: &str, captured: &[Expr]) {
        let functions = self.functions;
        for (index, function) in functions.iter().enumerate().filter(|(_, function)| function.name == name) {
            let is_new = self.known[index].captured != captured.len();
            self.known[index].captured = captured.len();
            self.news(is_new);
            for (param, outer) in function.params.iter().zip(captured) {
                let held = self.expr(outer);
                self.bind(index + 1, param, &held);
                if let Expr::Variable(outer, ..) = outer {
                    let held = self.variable_of(index + 1, param);
                    self.assign(&outer.1, &held);
                }
            }
        }
    }

    /// A call of a function of the language, `name(first, ..)`, which is also `first.name(..)`.
    fn function(&mut self, call: &FnCallExpr, at: Position, args: &[Held]) -> Held {
        match (call.name.as_str(), call.args.as_slice()) {
            ("on_end", _) => self.has_end(),
            (POINTER, [Expr::StringConstant(name, _)]) => {
                self.point(name);
                if self.is_method(name) {
                    self.unnamed(at);
                } else if is_wait(name) {
                    self.unnamed_read(at);
                }
                return Held::default();
            }
            (POINTER, _) => {
                self.point_all();
                self.unnamed(at);
                return Held::default();
            }
            _ => {}
        }
        let Some((first, rest)) = args.split_first() else { return data() };
        let mut is_command = !first.direct.is_empty() && !first.is_unknown && first.inside.is_empty();
        for path in &first.direct {
            is_command &= self.reach(path, call, &call.args[1..], at, false);
        }
        if first.is_unknown && self.is_method(&call.name) {
            self.unnamed(at);
        }
        let answered = self.answered(first, call, is_command);
        if is_command {
            return answered;
        }
        self.wait(first, &call.name, &call.args[1..], at);
        let owner = match &call.args[0] {
            Expr::Variable(name, ..) => Some(name.1.as_str()),
            Expr::ThisPtr(_) => Some(THIS),
            _ => None,
        };
        self.native(call, at, Some(first), rest, owner).or(&answered)
    }

    /// A call of the text's own function `index`, on the value `this` of a variable when it is called as a method.
    pub fn call_own(&mut self, index: usize, args: &[Held], this: Option<(&Held, Option<&str>)>) -> Held {
        self.known[index].is_called = true;
        let functions = self.functions;
        for (param, arg) in functions[index].params.iter().zip(args) {
            self.bind(index + 1, param, arg);
        }
        if let Some((held, owner)) = this {
            self.bind(index + 1, THIS, held);
            if let Some(owner) = owner {
                // the function may have changed it, or a part of it
                let after = self.variable_of(index + 1, THIS).mixed();
                self.assign(owner, &after);
                if self.changed.contains(&(index + 1, THIS.to_owned())) {
                    self.changed.insert((self.scope, owner.to_owned()));
                }
            }
        }
        self.known[index].returned.clone()
    }

    /// A call of a function of the language on `first` with `args`; `owner` is the variable `first` is in. It may keep
    /// each value in any other, and give any of them to a function the text made a value of.
    pub fn native(&mut self, call: &FnCallExpr, at: Position, first: Option<&Held>, args: &[Held], owner: Option<&str>) -> Held {
        let name = call.name.as_str();
        let all = args.iter().chain(first).fold(Held::default(), |held, arg| held.or(&arg.mixed()));
        if takes_a_name(name) {
            self.by_name(call, at, args, &all);
        }
        if is_plain(name) {
            return data();
        }
        let is_new = self.escaped.add(&all);
        self.news(is_new);
        let given = all.or(&self.from_pointers).or(&data());
        if let Some(owner) = owner {
            self.assign(owner, &given.contained());
            if !is_reading(name) && is_changing(name) {
                self.changed.insert((self.scope, owner.to_owned()));
            }
        }
        given
    }

    /// `call` may take a function by its name in a text, and call it with an element of `all`.
    fn by_name(&mut self, call: &FnCallExpr, at: Position, args: &[Held], all: &Held) {
        // the arguments of the text: without the list when it stands before the dot
        let written = &call.args[call.args.len().saturating_sub(args.len())..];
        for (arg, held) in written.iter().zip(args) {
            let may_be_command = match arg {
                Expr::StringConstant(name, _) => {
                    self.point(name);
                    self.is_method(name)
                }
                _ if held.is_text => {
                    self.point_all();
                    true
                }
                _ => false,
            };
            if may_be_command && all.may_be_path() {
                self.unnamed(at);
            }
        }
    }
}
