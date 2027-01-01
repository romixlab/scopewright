//! The look at a whole text: what each variable may hold, then the list of the commands it can reach.
//!
//! The text is not run, and its order is not followed: a variable may hold whatever is given to it anywhere. The look is
//! repeated until nothing new is found, then once more to write the list.

use super::chain::Write;
use super::held::Held;
use super::names::{Meaning, Names};
use super::text::{Function, FunctionIndex, Head, Lines};
use crate::engine::place;
use crate::node::root;
use rhai::{ASTFlags, Expr, Position, Stmt};
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::Effects;
use sw_script::check::no_such;
use sw_script::table::ANY_INDEX;
use sw_script::{Checked, CommandKind, Named, Noted, Steps, Table};
use sw_script_api::{Severity, TextPlace};

/// Most looks at a text. One that still gives something new then has unknown variables.
const LOOKS_MAX: usize = 24;
/// Most steps of all looks at a text together: a statement, an expression, a path or a function that is looked at is
/// one. That is a few seconds of an optimized build. A text that needs more is refused, since it cannot be told what it
/// does.
const STEPS_MAX: Steps = Steps::new(4_000_000);
/// What is said of such a text.
const TOO_LONG: &str = "this text takes too long to check, so it cannot run: shorten it, or split it into several scripts";
/// Most reads, most other calls and most findings kept of one text: more than a report shows.
const NOTES_MAX: usize = 4_096;
/// The name of the value a method is called on.
pub const THIS: &str = "this";

/// What is kept of each function of the text.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// What it may give back.
    pub returned: Held,
    /// What each of its parameters may get from a call, by the place of the parameter.
    pub given: Vec<Held>,
    /// Whether a value of the text may be this function, so anything may call it.
    pub is_pointed: bool,
    /// How many of its first parameters are variables it captured.
    pub captured: usize,
}

/// What a variable may hold.
#[derive(Debug, Default)]
struct Variable {
    /// By scope.
    scopes: BTreeMap<usize, Held>,
    /// In any scope.
    any: Held,
}

/// The list, while it is written.
#[derive(Debug, Default)]
struct Notes {
    /// The calls that only read, apart from the others: however many there are, they take no place of one that does more.
    reads: BTreeMap<(TextPlace, Option<String>), Effects>,
    calls: BTreeMap<(TextPlace, Option<String>), Effects>,
    findings: Vec<Noted>,
    has_on_end: bool,
    /// The names of the app that the text gives to something of its own, as far as that was told.
    hinted: BTreeSet<String>,
}

/// A look at a text.
pub struct Scan<'a> {
    pub table: &'a Table,
    pub functions: &'a [Function],
    pub lines: &'a Lines<'a>,
    /// Whether the text may use commands.
    pub is_program: bool,
    pub known: Vec<Known>,
    /// Whether some function runs with the variables of its caller: `f!()`.
    pub is_open: bool,
    /// What a function may get that something unknown calls.
    pub escaped: Held,
    /// What such a function may give back.
    pub from_pointers: Held,
    /// The variables whose value the text changes in its place, by scope.
    pub changed: BTreeSet<(usize, String)>,
    /// Each scope with the functions it calls by their name.
    pub called: BTreeSet<(usize, usize)>,
    /// Whether the text may give a map a function called `next`.
    pub makes_next: bool,
    /// The scope that is looked at: 0 for the text outside functions, then one for each function.
    pub scope: usize,
    /// What each name stands for.
    names: Names<'a>,
    own: BTreeMap<(&'a str, usize), FunctionIndex>,
    variables: BTreeMap<String, Variable>,
    methods: BTreeSet<&'a str>,
    properties: BTreeSet<&'a str>,
    thrown: Held,
    broken: Held,
    is_lost: bool,
    /// Whether all variables are known, so a name without one is nobody's.
    is_settled: bool,
    has_news: bool,
    /// Those taken so far, by all looks together.
    steps: Steps,
    notes: Option<Notes>,
}

impl<'a> Scan<'a> {
    /// A look at a text with `functions`, `lines` and `body` outside the functions, against `table`.
    pub fn new(table: &'a Table, body: &[Stmt], functions: &'a [Function], lines: &'a Lines<'a>, is_program: bool) -> Self {
        let names = |is_property: bool| {
            let of_kind = table.iter().filter(move |command| (command.kind == CommandKind::Property) == is_property);
            of_kind.map(|command| command.item.ident.as_str()).collect()
        };
        let own = FunctionIndex::each(functions).flat_map(|(index, function)| {
            let of_head = move |head: &Head| ((function.name.as_str(), head.params.len()), index);
            function.heads.iter().map(of_head)
        });
        Self {
            table,
            functions,
            lines,
            is_program,
            known: vec![Known::default(); functions.len()],
            is_open: false,
            escaped: Held::default(),
            from_pointers: Held::default(),
            changed: BTreeSet::new(),
            called: BTreeSet::new(),
            makes_next: false,
            scope: 0,
            names: Names::new(body, functions, |name| root(name, |path| table.is_area(path)).is_some()),
            own: own.collect(),
            steps: Steps::new(0),
            variables: BTreeMap::new(),
            methods: names(false),
            properties: names(true),
            thrown: Held::default(),
            broken: Held::default(),
            is_lost: false,
            is_settled: false,
            has_news: false,
            notes: None,
        }
    }

    /// Looks at `body`, the text outside functions, and at each function. Adds what it finds to `checked`.
    pub fn run(mut self, body: &[Stmt], checked: &mut Checked) {
        self.settle(body);
        if self.is_program {
            self.is_settled = true;
            self.free_functions();
            self.settle(body);
        }
        self.notes = Some(Notes::default());
        self.look(body);
        self.hint_functions();
        if self.is_spent() {
            checked.findings.push(crate::walk::error_at(None, TOO_LONG.to_owned()));
            let anything = Named {
                at: TextPlace { line: 1, column: 1 },
                path: None,
                effects: Effects::DESTRUCTIVE,
            };
            checked.calls.extend(Some(anything).filter(|_| self.is_program));
            return;
        }
        let mut notes = self.notes.unwrap_or_default();
        notes.calls.append(&mut notes.reads);
        checked.has_on_end |= notes.has_on_end;
        checked.findings.extend(notes.findings);
        checked
            .calls
            .extend(notes.calls.into_iter().map(|((at, path), effects)| Named { at, path, effects }));
    }

    /// Looks at the text until nothing new is found.
    fn settle(&mut self, body: &[Stmt]) {
        for _ in 0..LOOKS_MAX {
            self.has_news = false;
            self.look(body);
            if !self.has_news || self.is_spent() {
                return;
            }
        }
        self.is_lost = true;
    }

    /// A function nothing calls may be called with anything one day: what it does with its parameters is not named.
    fn free_functions(&mut self) {
        let functions = self.functions;
        for index in self.uncalled() {
            for name in functions[index].names.iter().map(String::as_str).chain([THIS]) {
                self.bind(index + 1, name, &Held::unknown());
            }
        }
    }

    /// One look at the whole text.
    fn look(&mut self, body: &[Stmt]) {
        self.pointed_functions();
        self.scope = 0;
        self.statements(body);
        let functions = self.functions;
        for (index, function) in FunctionIndex::each(functions) {
            self.scope = index.scope();
            self.hand_over(index, function);
            let value = if function.is_joined() {
                function.body.iter().fold(Held::default(), |held, statement| held.or(&self.statement(statement)))
            } else {
                self.statements(&function.body)
            };
            self.returns(&value);
        }
    }

    /// Notes that a call gives `held` to the function `index`, for its parameter at `place`.
    ///
    /// The functions of one name may each call that parameter something else: a call notes it once, and [Self::hand_over]
    /// gives it to each of these names, once in a look.
    pub fn give(&mut self, index: FunctionIndex, place: usize, held: &Held) {
        self.spend(1);
        let given = &mut self.known[index.get()].given;
        if given.len() <= place {
            given.resize(place + 1, Held::default());
        }
        let is_new = given[place].add(held);
        self.news(is_new);
    }

    /// Gives the parameters of `function`, the one at `index`, what the calls gave for them.
    fn hand_over(&mut self, index: FunctionIndex, function: &Function) {
        let given = self.known[index.get()].given.clone();
        for head in &function.heads {
            for (param, held) in head.params.iter().zip(&given) {
                self.bind(index.scope(), param, held);
            }
        }
    }

    /// Gives each function a value may be what may reach it, and gathers what these functions give back.
    fn pointed_functions(&mut self) {
        let mut given = Held::default();
        let escaped = self.escaped.clone();
        let functions = self.functions;
        for (index, function) in functions.iter().enumerate() {
            let known = &self.known[index];
            if !known.is_pointed {
                continue;
            }
            given.add(&known.returned);
            let captured = known.captured;
            let free = function.heads.iter().flat_map(|head| head.params.iter().skip(captured).map(String::as_str));
            for name in free.chain([THIS]) {
                self.bind(index + 1, name, &escaped);
            }
            given.add(&self.variable_of(index + 1, THIS));
        }
        self.from_pointers = given;
    }

    /// Notes `steps` more steps of the look.
    pub fn spend(&mut self, steps: usize) {
        self.steps = Steps::new(self.steps.get().saturating_add(u64::try_from(steps).unwrap_or(u64::MAX)));
    }

    /// Whether the look took all its steps: what is left of the text is passed over then.
    fn is_spent(&self) -> bool {
        self.steps > STEPS_MAX
    }

    /// Notes that something new was found when `is_new`.
    pub fn news(&mut self, is_new: bool) {
        self.has_news |= is_new;
    }

    /// What `name` stands for here; `is_found` says whether the parser found where it is made.
    pub fn meaning(&self, name: &str, is_found: bool) -> Meaning {
        self.names.meaning(self.scope, name, is_found)
    }

    /// Whether `name` may be a variable of the text here.
    pub fn is_made(&self, name: &str, is_found: bool) -> bool {
        self.meaning(name, is_found).is_own
    }

    /// The path of the area or the device that the app has as `name`.
    pub fn app(&self, name: &str) -> Option<String> {
        root(name, |path| self.table.is_area(path))
    }

    /// What `name` at `at` may be. When nothing has that name, a device that connects before the run may: it is noted as
    /// a read when it `is_read` at most.
    pub fn variable(&mut self, name: &str, is_found: bool, at: Position, is_read: bool) -> Held {
        let meaning = self.meaning(name, is_found);
        let mut held = Held::default();
        if meaning.is_own {
            held.add(&self.variable_of(self.scope, name));
        }
        if meaning.is_function {
            self.point(name);
            held.add(&Held::function());
        }
        if !meaning.is_free {
            return held;
        }
        match self.app(name) {
            Some(path) => held.or(&Held::node(path)),
            None if meaning.is_only_free() => self.nobody(name, at, is_read),
            None => held,
        }
    }

    /// What the name `name` at `at` may be, which nothing has.
    fn nobody(&mut self, name: &str, at: Position, is_read: bool) -> Held {
        if !self.is_settled {
            return Held::default();
        }
        if is_read {
            self.unnamed_read(at);
        } else {
            self.unnamed(at);
        }
        self.warning(at, format!("`{name}` is no variable here, and no device with that name is connected"));
        Held::unknown()
    }

    /// Notes that the text changes the value of the variable `name` in its place.
    pub fn change(&mut self, name: &str) {
        let is_new = self.changed.insert((self.scope, name.to_owned()));
        self.news(is_new);
    }

    /// Adds `held` to what the variable `name` of `scope` may hold.
    pub fn bind(&mut self, scope: usize, name: &str, held: &Held) {
        self.spend(1);
        if self.is_spent() {
            return;
        }
        // a function called with `f!()` sees the variables of its caller, so a name is one variable then
        let scope = if self.is_open { 0 } else { scope };
        let variable = self.variables.entry(name.to_owned()).or_default();
        variable.any.add(held);
        let is_new = variable.scopes.entry(scope).or_default().add(held);
        self.news(is_new);
    }

    /// Adds `held` to what the variable `name` may hold here.
    pub fn assign(&mut self, name: &str, held: &Held) {
        self.bind(self.scope, name, held);
    }

    /// What the variable `name` of `scope` may hold; what any of that name does, when the scope has none.
    pub fn variable_of(&self, scope: usize, name: &str) -> Held {
        if self.is_lost {
            return Held::unknown();
        }
        let Some(variable) = self.variables.get(name) else {
            return Held::default();
        };
        variable.scopes.get(&scope).filter(|_| !self.is_open).unwrap_or(&variable.any).clone()
    }

    /// The function of the text with the name `name` and `params` parameters.
    pub fn find(&self, name: &str, params: usize) -> Option<FunctionIndex> {
        self.own.get(&(name, params)).copied()
    }

    /// The functions of the text with the name `name`, by how many parameters they have.
    pub fn with_name(&self, name: &str) -> Vec<FunctionIndex> {
        self.own.range((name, 0)..=(name, usize::MAX)).map(|(_, index)| *index).collect()
    }

    fn returns(&mut self, value: &Held) {
        if let Some(index) = self.scope.checked_sub(1) {
            let is_new = self.known[index].returned.add(value);
            self.news(is_new);
        }
    }

    /// Looks at `statements`. Gives what the last one may be.
    pub fn statements(&mut self, statements: &[Stmt]) -> Held {
        statements.iter().fold(Held::default(), |_, statement| self.statement(statement))
    }

    fn statement(&mut self, statement: &Stmt) -> Held {
        self.spend(1);
        if self.is_spent() {
            return Held::unknown();
        }
        match statement {
            Stmt::Noop(_) | Stmt::Share(..) => Held::default(),
            Stmt::Expr(expr) => self.alone(expr),
            Stmt::FnCall(call, at) => self.call(call, *at, true),
            Stmt::Block(block) => self.statements(block.statements()),
            Stmt::Var(parts, ..) => {
                let held = self.expr(&parts.1);
                self.name_made(&parts.0.name, parts.0.pos, &held);
                Held::default()
            }
            Stmt::Assignment(parts) => {
                self.assignment(parts.0.is_op_assignment(), &parts.1.lhs, &parts.1.rhs);
                Held::default()
            }
            Stmt::Return(value, flags, _) => {
                self.leave(value.as_deref(), flags.contains(ASTFlags::BREAK));
                Held::default()
            }
            Stmt::BreakLoop(value, ..) => {
                self.breaks(value.as_deref());
                Held::default()
            }
            other => self.flow(other),
        }
    }

    /// An expression that is a whole statement.
    fn alone(&mut self, expr: &Expr) -> Held {
        match expr {
            Expr::FnCall(call, at) => self.call(call, *at, true),
            expr => self.expr(expr),
        }
    }

    /// `break value` of a loop.
    fn breaks(&mut self, value: Option<&Expr>) {
        let held = value.map(|value| self.expr(value)).unwrap_or_default();
        let is_new = self.broken.add(&held);
        self.news(is_new);
    }

    /// `return value`, or `throw value` when it `is_throw`.
    fn leave(&mut self, value: Option<&Expr>, is_throw: bool) {
        let held = value.map(|value| self.expr(value)).unwrap_or_default();
        if is_throw {
            let is_new = self.thrown.add(&held);
            self.news(is_new);
        } else {
            self.returns(&held);
        }
    }

    /// A statement that chooses or repeats others.
    fn flow(&mut self, statement: &Stmt) -> Held {
        match statement {
            Stmt::If(flow, _) => {
                self.expr(&flow.expr);
                let then = self.statements(flow.body.statements());
                then.or(&self.statements(flow.branch.statements()))
            }
            Stmt::Switch(parts, _) => {
                self.expr(&parts.0);
                let mut held = Held::default();
                for case in &parts.1.expressions {
                    self.expr(&case.lhs);
                    held.add(&self.expr(&case.rhs));
                }
                held
            }
            Stmt::While(flow, _) | Stmt::Do(flow, ..) => {
                self.expr(&flow.expr);
                self.statements(flow.body.statements());
                self.broken.clone()
            }
            Stmt::For(parts, _) => {
                let list = self.expr(&parts.2.expr);
                let element = self.each(&list);
                self.name_made(&parts.0.name, parts.0.pos, &element);
                if let Some(counter) = &parts.1 {
                    self.name_made(&counter.name, counter.pos, &Held::default());
                }
                self.statements(parts.2.body.statements());
                self.broken.clone()
            }
            Stmt::TryCatch(flow, _) => {
                let tried = self.statements(flow.body.statements());
                if let Expr::Variable(name, _, at) = &flow.expr {
                    let thrown = self.thrown.clone().or(&Held::text());
                    self.name_made(&name.1, *at, &thrown);
                }
                tried.or(&self.statements(flow.branch.statements()))
            }
            // a statement of a later version of the language: it may do anything
            other => {
                self.unnamed(other.position());
                Held::unknown()
            }
        }
    }

    /// What an element of `list` may be; the elements of an array of the API as well.
    fn each(&self, list: &Held) -> Held {
        let arrays = list.direct.iter().filter(|path| self.table.command(path).is_some());
        arrays.fold(list.elements(), |held, path| held.or(&Held::node(format!("{path}{ANY_INDEX}"))))
    }

    /// A variable the text makes.
    fn name_made(&mut self, name: &str, at: Position, held: &Held) {
        self.hint(name, at, "variable");
        self.bind(self.scope, name, held);
    }

    fn assignment(&mut self, is_op: bool, target: &Expr, value: &Expr) {
        let mut held = self.expr(value);
        if is_op {
            held = held.mixed();
        }
        match target {
            Expr::Variable(name, _, at) => {
                let meaning = self.meaning(&name.1, name.0.is_some());
                if meaning.is_own {
                    self.assign(&name.1, &held);
                } else if meaning.is_free {
                    self.no_variable(&name.1, *at);
                }
                if is_op {
                    self.change(&name.1);
                }
            }
            Expr::ThisPtr(_) => {
                self.assign(THIS, &held);
                self.change(THIS);
            }
            Expr::Dot(..) | Expr::Index(..) => {
                let value = Some(value).filter(|_| !is_op);
                self.chain(target, Some(Write { held: &held, value }));
            }
            other => {
                self.expr(other);
            }
        }
    }

    /// Looks at `expr`. Gives what it may be.
    pub fn expr(&mut self, expr: &Expr) -> Held {
        self.spend(1);
        if self.is_spent() {
            return Held::unknown();
        }
        match expr {
            Expr::Variable(name, _, at) => self.variable(&name.1, name.0.is_some(), *at, false),
            Expr::ThisPtr(_) => self.variable_of(self.scope, THIS),
            Expr::Stmt(block) => self.statements(block.statements()),
            Expr::FnCall(call, at) => self.call(call, *at, false),
            Expr::Dot(..) | Expr::Index(..) => self.chain(expr, None),
            Expr::And(values, _) | Expr::Or(values, _) => {
                self.all(values.iter());
                Held::default()
            }
            Expr::Coalesce(values, _) => self.all(values.iter()),
            other => self.literal(other),
        }
    }

    /// Looks at `expr`, a value the text writes out. Gives what it may be.
    fn literal(&mut self, expr: &Expr) -> Held {
        match expr {
            Expr::DynamicConstant(value, _) => {
                let is_function = self.constant(value, 0);
                // a function is no text, so a list that gets one gets no name
                let held = if value.is_fnptr() { Held::default() } else { super::chain::data() };
                Held { is_function, ..held }
            }
            Expr::StringConstant(text, _) => {
                self.may_make(text);
                Held::text()
            }
            Expr::InterpolatedString(parts, _) => {
                self.all(parts.iter());
                Held::text()
            }
            Expr::Array(values, _) => self.all(values.iter()).contained(),
            Expr::Map(parts, _) => {
                parts.0.iter().for_each(|(key, _)| self.may_make(&key.name));
                self.all(parts.0.iter().map(|(_, value)| value)).contained()
            }
            Expr::BoolConstant(..) | Expr::IntegerConstant(..) | Expr::FloatConstant(..) | Expr::CharConstant(..) | Expr::Unit(_) => {
                Held::default()
            }
            // a property and a method stand in chains; the rest is of a later version of the language
            other => {
                self.unnamed(other.position());
                Held::unknown()
            }
        }
    }

    /// Looks at each of `values`. Gives what one of them may be.
    fn all<'e>(&mut self, values: impl Iterator<Item = &'e Expr>) -> Held {
        values.fold(Held::default(), |held, value| held.or(&self.expr(value)))
    }

    /// Whether some command that is called, opened or sent to has the name `name`.
    pub fn is_method(&self, name: &str) -> bool {
        self.methods.contains(name) || matches!(name, "open" | "send")
    }

    /// Whether some property of the API has the name `name`.
    pub fn is_property(&self, name: &str) -> bool {
        self.properties.contains(name)
    }

    /// Whether the list is being written.
    pub fn is_noting(&self) -> bool {
        self.notes.is_some()
    }

    /// Notes the command at `path`.
    pub fn named(&mut self, at: Position, path: String, effects: Effects) {
        self.note(at, Some(path), effects);
    }

    /// Notes something the text does and does not name. An analysis and a decoder reach no command, so there is none.
    pub fn unnamed(&mut self, at: Position) {
        if self.is_program {
            self.note(at, None, Effects::DESTRUCTIVE);
        }
    }

    /// Notes what may be the read of a property the text does not name. It only reads, so the gate does not ask.
    pub fn unnamed_read(&mut self, at: Position) {
        if self.is_program {
            self.note(at, None, Effects::READ);
        }
    }

    fn note(&mut self, at: Position, path: Option<String>, effects: Effects) {
        let Some(notes) = &mut self.notes else { return };
        let at = place(at).unwrap_or(TextPlace { line: 1, column: 1 });
        let key = (at, path);
        if notes.calls.contains_key(&key) {
            return;
        }
        let kept = if effects.is_read() {
            &mut notes.reads
        } else {
            notes.reads.remove(&key);
            &mut notes.calls
        };
        if kept.len() < NOTES_MAX {
            kept.insert(key, effects);
        }
    }

    /// Notes that the script gives an `on_end`.
    pub fn has_end(&mut self) {
        if let Some(notes) = &mut self.notes {
            notes.has_on_end = true;
        }
    }

    /// Notes the error `message`.
    pub fn error(&mut self, at: Position, message: String) {
        self.finding(Severity::Error, at, message);
    }

    /// Notes that `path` names no command. The nearest name takes time to find, so only when the error is kept.
    pub fn no_command(&mut self, at: Position, path: &str) {
        if self.notes.as_ref().is_some_and(|notes| notes.findings.len() < NOTES_MAX) {
            self.error(at, no_such(path, self.table));
        }
    }

    /// Notes the warning `message`.
    pub fn warning(&mut self, at: Position, message: String) {
        self.finding(Severity::Warning, at, message);
    }

    fn finding(&mut self, severity: Severity, at: Position, message: String) {
        if let Some(notes) = self.notes.as_mut().filter(|notes| notes.findings.len() < NOTES_MAX) {
            notes.findings.push(Noted { severity, at: place(at), message });
        }
    }

    /// Notes that the text gives a value to `name`, an area or a device: neither takes one.
    fn no_variable(&mut self, name: &str, at: Position) {
        if let Some(path) = self.app(name).filter(|_| self.is_program) {
            let what = if path == name { "an area of the app" } else { "a device" };
            self.error(
                at,
                format!("`{name}` is {what} and takes no value: `let {name} = ..` makes a variable of that name"),
            );
        }
    }

    /// Warns once that the text has a `what` named `name`, when the app has something of that name as well.
    fn hint(&mut self, name: &str, at: Position, what: &str) {
        let Some(path) = self.app(name).filter(|_| self.is_program) else {
            return;
        };
        let is_new = self.notes.as_mut().is_some_and(|notes| notes.hinted.insert(name.to_owned()));
        if !is_new {
            return;
        }
        let other = if path == name {
            format!("not the area `{name}` of the app")
        } else {
            format!("not the device, which is `{path}` as well")
        };
        self.warning(at, format!("`{name}` is a {what} of this script here, {other}"));
    }

    /// Warns of each function and each parameter with a name of the app. A closure has the names it captured as its first
    /// parameters, the app's own among them.
    fn hint_functions(&mut self) {
        let functions = self.functions;
        for (index, function) in functions.iter().enumerate() {
            let captured = self.known[index].captured;
            for head in &function.heads {
                self.hint(&function.name, head.at, "function");
                for name in head.params.iter().skip(captured) {
                    self.hint(name, head.at, "variable");
                }
            }
        }
    }
}
