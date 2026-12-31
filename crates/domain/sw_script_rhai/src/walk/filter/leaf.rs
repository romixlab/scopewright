//! A leaf of a filter that is no test of one field, as `speed * 2 > limit` or `data[0] == 1`: it runs as bytecode, with a value of
//! each field it names.
//!
//! It reads those values and nothing else: the engine has no clock, no files and no commands, and a leaf has no statements. Bytes
//! and addresses are lists of bytes here, as in every script.

use super::Reader;
use crate::bytes;
use crate::engine::{Failed, Meter, engine, meter};
use crate::value::to_script;
use rhai::grain::{Compiler, Program, Vm};
use rhai::{AST, ASTFlags, Dynamic, Engine, EvalAltResult, Expr, Map, Module, Position, Scope, Stmt};
use std::sync::{Arc, Mutex, PoisonError};
use sw_filter::{Evaluate, FilterError, Held, Kind, Test};
use sw_script::{Go, Limits, Steps, Value};

/// Most steps for one item. A leaf has no loop, so only what it does with long texts and bytes takes many.
const STEPS_MAX: Steps = Steps::new(2_000);

/// The test that `expr` is, once `reader` knows the names it has.
pub(super) fn test(reader: &mut Reader<'_>, expr: &Expr) -> Result<Test, FilterError> {
    let mut fields = Fields { reader, found: Vec::new() };
    fields.within(expr)?;
    let found = fields.found;
    apart(reader, &found)?;
    let (names, kinds): (Vec<String>, Vec<Kind>) = found.into_iter().map(|(name, kind, _)| (name, kind)).unzip();
    let running = Running::new(expr, names.clone());
    running.try_out(&kinds).map_err(|(at, why)| {
        let at = if at.is_none() { expr.start_position() } else { at };
        reader.wrong(at, why)
    })?;
    let is_unequal = matches!(expr, Expr::FnCall(call, _) if call.name == "!=");
    Ok(reader.built.leaf(names, is_unequal, Arc::new(running)))
}

/// Refuses a name that is also the group of another one: `a` and `a.b` are no values of one item for a script.
fn apart(reader: &Reader<'_>, found: &[(String, Kind, Position)]) -> Result<(), FilterError> {
    let is_group = |name: &str| found.iter().any(|(other, ..)| other.strip_prefix(name).is_some_and(|rest| rest.starts_with('.')));
    match found.iter().find(|(name, ..)| is_group(name)) {
        Some((name, _, at)) => Err(reader.wrong(*at, format!("{name} and a field in it stand in one comparison: split it in two"))),
        None => Ok(()),
    }
}

/// The fields an expression names.
struct Fields<'r, 't> {
    reader: &'r mut Reader<'t>,
    /// Each once, with its place.
    found: Vec<(String, Kind, Position)>,
}

/// The dotted name at the start of a chain, as far as it was read.
#[derive(Default)]
struct Start {
    name: String,
    at: Position,
    /// A call, an index or something else than a name ended it.
    is_over: bool,
}

impl Start {
    /// Takes `expr` where it is the next part of the name; whether it is.
    fn takes(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Variable(variable, _, at) if self.is_new() => {
                self.name.push_str(&variable.1);
                self.at = *at;
            }
            Expr::Property(property, _) if !self.is_over => {
                self.name.push('.');
                self.name.push_str(&property.2);
            }
            _ => return false,
        }
        true
    }

    /// Whether nothing of the chain was read yet.
    fn is_new(&self) -> bool {
        self.name.is_empty() && !self.is_over
    }
}

/// Whether `expr` is a part of a chain, not a value one may start with.
fn is_link(expr: &Expr) -> bool {
    matches!(expr, Expr::Property(..) | Expr::Dot(..) | Expr::Index(..))
}

impl Fields<'_, '_> {
    /// Takes the fields that `expr` names.
    fn within(&mut self, expr: &Expr) -> Result<(), FilterError> {
        match expr {
            Expr::DynamicConstant(..)
            | Expr::BoolConstant(..)
            | Expr::IntegerConstant(..)
            | Expr::FloatConstant(..)
            | Expr::CharConstant(..)
            | Expr::StringConstant(..)
            | Expr::Unit(_) => Ok(()),
            Expr::Array(parts, _) => parts.iter().try_for_each(|part| self.within(part)),
            Expr::And(parts, _) | Expr::Or(parts, _) => parts.iter().try_for_each(|part| self.within(part)),
            Expr::FnCall(call, _) => call.args.iter().try_for_each(|part| self.within(part)),
            Expr::Variable(..) | Expr::Dot(..) | Expr::Index(..) => {
                let mut start = Start::default();
                self.chain(expr, &mut start)?;
                self.end(&mut start)
            }
            other => Err(self.reader.not_yet(other.start_position())),
        }
    }

    /// Follows the chain `expr`, whose name so far is `start`.
    fn chain(&mut self, expr: &Expr, start: &mut Start) -> Result<(), FilterError> {
        if start.takes(expr) {
            return Ok(());
        }
        match expr {
            Expr::Dot(both, flags, _) if !flags.contains(ASTFlags::NEGATED) => {
                self.chain(&both.lhs, start)?;
                self.chain(&both.rhs, start)
            }
            Expr::Index(both, flags, _) if !flags.contains(ASTFlags::NEGATED) => self.indexed((&both.lhs, &both.rhs), start),
            Expr::MethodCall(call, _) => {
                self.end(start)?;
                call.args.iter().try_for_each(|part| self.within(part))
            }
            // a value at the start, as in `(a + b).abs()`
            other if start.is_new() && !is_link(other) => {
                start.is_over = true;
                self.within(other)
            }
            other => Err(self.reader.not_yet(other.start_position())),
        }
    }

    /// The chain `of` with the index `at` after it, which ends the name.
    fn indexed(&mut self, (of, at): (&Expr, &Expr), start: &mut Start) -> Result<(), FilterError> {
        self.chain(of, start)?;
        self.end(start)?;
        self.index(at, start)
    }

    /// An index and what follows it. The parser puts both into one: `data[0].abs()` is `data` at `0.abs()`.
    fn index(&mut self, expr: &Expr, start: &mut Start) -> Result<(), FilterError> {
        match expr {
            Expr::Dot(both, ..) | Expr::Index(both, ..) => {
                // with a name here, what follows could belong to either
                if !matches!(both.lhs, Expr::IntegerConstant(..)) {
                    return Err(self.reader.not_yet(both.lhs.start_position()));
                }
                match expr {
                    Expr::Index(..) => self.index(&both.rhs, start),
                    _ => self.chain(&both.rhs, start),
                }
            }
            other => self.within(other),
        }
    }

    /// Takes the field that `start` names, once.
    fn end(&mut self, start: &mut Start) -> Result<(), FilterError> {
        if std::mem::replace(&mut start.is_over, true) || start.name.is_empty() {
            return Ok(());
        }
        let (name, at) = (std::mem::take(&mut start.name), start.at);
        self.reader.count(at)?;
        let named = self.reader.named(&name, at)?;
        let kind = named.with_value(&name).map_err(|why| self.reader.wrong(at, why))?;
        if self.found.iter().all(|(known, ..)| *known != name) {
            self.found.push((name, kind, at));
        }
        Ok(())
    }
}

/// An expression, compiled.
struct Running {
    engine: Engine,
    program: Program<'static>,
    names: Vec<String>,
    /// Counts the steps for one item, so one is worked out at a time.
    meter: Mutex<Arc<Meter>>,
}

impl Running {
    fn new(expr: &Expr, names: Vec<String>) -> Self {
        let limits = Limits { steps_max: STEPS_MAX, ..Limits::default().of_a_look() };
        let mut engine = engine(&limits);
        let meter = meter(&mut engine, limits.steps_max, |_| Go::On);
        bytes::register(&mut engine, &meter);
        let program = Compiler::new().compile(&AST::new([Stmt::Expr(Box::new(expr.clone()))], Module::new()));
        Self { engine, program, names, meter: Mutex::new(meter) }
    }

    /// What the expression gives with `values`, one for each name.
    fn run(&self, values: impl Iterator<Item = Dynamic>) -> Result<Dynamic, Failed> {
        let mut fields = Map::new();
        for (name, value) in self.names.iter().zip(values) {
            put(&mut fields, name, value);
        }
        let mut scope = Scope::new();
        for (name, value) in fields {
            scope.push_dynamic(name.to_string(), value);
        }
        let meter = self.meter.lock().unwrap_or_else(PoisonError::into_inner);
        meter.begin();
        Vm::new(&self.engine).eval_with_scope(&mut scope, &self.program)
    }

    /// Runs once with made-up values of `kinds`: a function that is not there, and an answer that is no yes or no, are told as
    /// the filter is written. Where a kind is not known, or the values do not suit, nothing is told.
    fn try_out(&self, kinds: &[Kind]) -> Result<(), (Position, String)> {
        let Some(values) = kinds.iter().map(|kind| made_up(*kind)).collect::<Option<Vec<_>>>() else {
            return Ok(());
        };
        match self.run(values.into_iter()) {
            Ok(given) if !given.is_bool() => {
                let why = format!("a filter gives yes or no, and this gives {}: compare it with something", given.type_name());
                Err((Position::NONE, why))
            }
            Ok(_) => Ok(()),
            Err(error) => match *error {
                EvalAltResult::ErrorFunctionNotFound(called, at) => Err((at, format!("there is no function {called}"))),
                _ => Ok(()),
            },
        }
    }
}

impl Evaluate for Running {
    fn passes(&self, values: &[&Held]) -> Option<bool> {
        self.run(values.iter().map(|value| given(value))).ok()?.as_bool().ok()
    }
}

/// Puts `value` into `fields` under the dotted `name`, a map in a map for each dot.
fn put(fields: &mut Map, name: &str, value: Dynamic) {
    let Some((group, rest)) = name.split_once('.') else {
        fields.insert(name.into(), value);
        return;
    };
    let inner = fields.entry(group.into()).or_insert_with(|| Map::new().into());
    if let Some(mut inner) = inner.write_lock::<Map>() {
        put(&mut inner, rest, value);
    }
}

/// `value` as a script has it. A whole number past its integers is a float.
fn given(value: &Held) -> Dynamic {
    to_script(match value {
        Held::Whole(number) => i64::try_from(*number).map_or_else(|_| Value::Float(*number as f64), Value::Integer),
        Held::Real(number) => Value::Float(*number),
        Held::Flag(flag) => Value::Flag(*flag),
        Held::Bytes(bytes) => Value::Bytes(bytes.clone()),
        Held::Text(text) => Value::Text(text.clone()),
    })
}

/// A value a field of `kind` may have; `None` where its kind is not known.
fn made_up(kind: Kind) -> Option<Dynamic> {
    let bytes = |length: usize| Held::Bytes(vec![1; length]);
    Some(given(&match kind {
        Kind::Natural | Kind::Whole => Held::Whole(1),
        Kind::Real => Held::Real(1.0),
        Kind::Flag => Held::Flag(true),
        Kind::Mac => bytes(6),
        Kind::Ipv4 => bytes(4),
        Kind::Ipv6 | Kind::Bytes => bytes(16),
        Kind::Text => Held::Text("text".to_owned()),
        Kind::Any | Kind::Group => return None,
    }))
}
