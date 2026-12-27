//! Calls of the text's own functions and of the language's.

use super::chain::data;
use super::data::is_making;
use super::held::Held;
use super::scan::{Scan, THIS};
use super::text::FunctionIndex;
use super::waits::is_wait;
use super::words::{is_changing, is_plain, is_reading, makes_blocks, takes_a_name};
use rhai::{Array, Dynamic, Expr, FnCallExpr, FnPtr, Map, Position};
use std::collections::BTreeSet;

/// The function that makes a value of another one, by its name.
const POINTER: &str = "Fn";
/// The function that ties captured variables to a closure.
const CURRY: &str = "curry";
/// How deep a constant is looked into.
const CONSTANT_DEPTH_MAX: usize = 16;

impl Scan<'_> {
    /// Notes each function that the constant `value` holds. Gives whether it may hold one.
    pub fn constant(&mut self, value: &Dynamic, depth: usize) -> bool {
        self.spend(1);
        if let Some(pointer) = value.read_lock::<FnPtr>() {
            self.point(pointer.fn_name());
            true
        } else if depth >= CONSTANT_DEPTH_MAX {
            self.point_all();
            true
        } else if let Some(values) = value.read_lock::<Array>() {
            values.iter().fold(false, |holds, value| self.constant(value, depth + 1) || holds)
        } else if let Some(values) = value.read_lock::<Map>() {
            values.values().fold(false, |holds, value| self.constant(value, depth + 1) || holds)
        } else {
            false
        }
    }

    /// Notes that a value may be the function `name`.
    pub fn point(&mut self, name: &str) {
        for index in self.with_name(name) {
            let is_new = !std::mem::replace(&mut self.known[index.get()].is_pointed, true);
            self.news(is_new);
        }
    }

    /// Notes that a value may be any function.
    fn point_all(&mut self) {
        self.spend(self.known.len());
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
            return Held::function();
        }
        let args: Vec<Held> = call.args.iter().map(|arg| self.expr(arg)).collect();
        if call.op_token.is_some() {
            self.precedence(call, at);
            return args.iter().fold(Held::text(), |held, arg| held.or(&arg.mixed()));
        }
        let own = self.find(&call.name, args.len());
        self.copies(call, at, own, is_alone);
        match own {
            Some(index) => self.call_own(index, &args, None),
            None => self.function(call, at, &args),
        }
    }

    /// A closure shares the variables it captured with the text around it: each may hold what the other does.
    fn capture(&mut self, name: &str, captured: &[Expr]) {
        let functions = self.functions;
        for index in self.with_name(name) {
            let is_new = self.known[index.get()].captured != captured.len();
            self.known[index.get()].captured = captured.len();
            self.news(is_new);
            let heads = &functions[index.get()].heads;
            self.spend(heads.len().saturating_mul(captured.len()));
            for (place, outer) in captured.iter().enumerate() {
                let held = self.expr(outer);
                self.give(index, place, &held);
                if let Expr::Variable(outer, ..) = outer
                    && self.is_made(&outer.1, outer.0.is_some())
                {
                    for param in heads.iter().filter_map(|head| head.params.get(place)) {
                        let held = self.variable_of(index.scope(), param);
                        self.assign(&outer.1, &held);
                    }
                }
            }
        }
    }

    /// A call of `Fn`, which makes a value of the function a text names; of any, when the text is not known.
    fn pointer(&mut self, call: &FnCallExpr, at: Position) -> Held {
        if let [Expr::StringConstant(name, _)] = call.args.as_slice() {
            self.point(name);
            if self.is_method(name) || is_making(name) {
                self.unnamed(at);
            } else if is_wait(name) {
                self.unnamed_read(at);
            }
        } else {
            self.point_all();
            self.unnamed(at);
        }
        Held::function()
    }

    /// The variable of the text that `expr` is.
    fn owner_of<'e>(&self, expr: &'e Expr) -> Option<&'e str> {
        match expr {
            Expr::Variable(name, ..) => Some(name.1.as_str()).filter(|_| self.is_made(&name.1, name.0.is_some())),
            Expr::ThisPtr(_) => Some(THIS),
            _ => None,
        }
    }

    /// A call of a function of the language, `name(first, ..)`, which is also `first.name(..)`.
    fn function(&mut self, call: &FnCallExpr, at: Position, args: &[Held]) -> Held {
        if call.name.as_str() == POINTER {
            return self.pointer(call, at);
        }
        if call.name.as_str() == "on_end" {
            self.has_end();
        }
        let Some((first, rest)) = args.split_first() else { return data() };
        let left = self.commands(first, call, &call.args[1..], at, false);
        let is_command = first.is_only_paths() && left.direct.is_empty() && !first.is_function && !rest.iter().any(Held::is_no_value);
        let answered = self.answered(first, call, is_command);
        if is_command {
            return answered;
        }
        self.wait(first, &call.name, &call.args[1..], at);
        self.of_table(first, &call.name, at);
        let owner = self.owner_of(&call.args[0]);
        self.native(call, at, Some(&left), rest, owner).or(&answered)
    }

    /// A call of the text's own function `index`, on the value `this` of a variable when it is called as a method.
    pub fn call_own(&mut self, index: FunctionIndex, args: &[Held], this: Option<(&Held, Option<&str>)>) -> Held {
        self.called.insert((self.scope, index.get()));
        let scope = index.scope();
        for (place, arg) in args.iter().enumerate() {
            self.give(index, place, arg);
        }
        if let Some((held, owner)) = this {
            self.bind(scope, THIS, held);
            if let Some(owner) = owner {
                // the function may have changed it; the variable holds that, or a list or a map with it
                let after = self.variable_of(scope, THIS);
                self.assign(owner, &after.contained().or(&after));
                if self.changes_this(index) {
                    self.change(owner);
                }
            }
        }
        self.known[index.get()].returned.clone()
    }

    /// A call of a function of the language on `first` with `args`; `owner` is the variable `first` is in. It may keep
    /// each value in any other, and give any of them to a function the text made a value of.
    pub fn native(&mut self, call: &FnCallExpr, at: Position, first: Option<&Held>, args: &[Held], owner: Option<&str>) -> Held {
        let name = call.name.as_str();
        let all = args.iter().chain(first).fold(Held::default(), |held, arg| held.or(&arg.mixed()));
        if takes_a_name(name) {
            self.by_name(call, at, args, &all);
        }
        if makes_blocks(name) {
            return Held::blocks();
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
                self.change(owner);
            }
        }
        given
    }

    /// A call `held.name(..)` with `args` on what may be a map with a function `name`. Rhai calls that one before any
    /// other function of the name, with the map as `this`.
    pub fn function_in(&mut self, held: &Held, args: &[Held], owner: Option<&str>) -> Held {
        let all = args.iter().fold(held.mixed(), |all, arg| all.or(&arg.mixed()));
        let is_new = self.escaped.add(&all);
        self.news(is_new);
        let given = self.from_pointers.clone();
        if let Some(owner) = owner.filter(|_| self.pointed_changes_this()) {
            self.assign(owner, &given.contained().or(&given));
            self.change(owner);
        }
        given
    }

    /// Whether the function `index` of the text may change the value it is called on.
    fn changes_this(&self, index: FunctionIndex) -> bool {
        self.changed.contains(&(index.scope(), THIS.to_owned()))
    }

    /// Whether some function that a value may be changes the value it is called on.
    fn pointed_changes_this(&mut self) -> bool {
        self.spend(self.functions.len());
        let mut own = FunctionIndex::each(self.functions);
        own.any(|(index, _)| self.known[index.get()].is_pointed && self.changes_this(index))
    }

    /// Whether `arg` may be a function that changes the element it gets as `this`: `list.for_each(|| this = 0)`.
    pub fn changes_element(&mut self, arg: &Expr) -> bool {
        let is_changing = |name: &str| self.with_name(name).into_iter().any(|index| self.changes_this(index));
        match arg {
            Expr::DynamicConstant(value, _) => match value.read_lock::<FnPtr>() {
                Some(pointer) => is_changing(pointer.fn_name()),
                None => self.pointed_changes_this(),
            },
            Expr::StringConstant(name, _) => is_changing(name),
            Expr::IntegerConstant(..) | Expr::FloatConstant(..) | Expr::BoolConstant(..) | Expr::CharConstant(..) | Expr::Unit(_) => false,
            _ => self.pointed_changes_this(),
        }
    }

    /// The functions that the text around them never calls, directly or not. Of those that only others of them call,
    /// the first ones: `fn a(d) { b(d) }` counts, `b` does not. One that calls itself alone counts.
    pub fn uncalled(&self) -> Vec<usize> {
        let count = self.functions.len();
        let reached: Vec<BTreeSet<usize>> = (0..=count).map(|scope| self.reached_from(scope)).collect();
        let calls_back = |index: usize, scope: usize| {
            let caller = scope.checked_sub(1);
            caller.is_some_and(|caller| !self.known[caller].is_pointed && reached[index + 1].contains(&caller))
        };
        let is_uncalled = |index: &usize| {
            let mut callers = (0..=count).filter(|scope| reached[*scope].contains(index));
            !self.known[*index].is_pointed && callers.all(|scope| calls_back(*index, scope))
        };
        (0..count).filter(is_uncalled).collect()
    }

    /// The functions that the text of `scope` calls, directly or not.
    fn reached_from(&self, scope: usize) -> BTreeSet<usize> {
        let mut reached = BTreeSet::new();
        let mut left = vec![scope];
        while let Some(scope) = left.pop() {
            for (_, index) in self.called.range((scope, 0)..=(scope, usize::MAX)) {
                if reached.insert(*index) {
                    left.push(index + 1);
                }
            }
        }
        reached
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
