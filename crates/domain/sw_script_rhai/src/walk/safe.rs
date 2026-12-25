//! `safe(#{ .. })`: the values a script declares as safe (SCR-9), read from the text alone. So they are known before the
//! run, and when the script hangs or its process died.

use super::error_at;
use super::text::Function;
use super::texts::each;
use crate::engine::place;
use crate::value::{from_script, quantity};
use rhai::{ASTNode, Expr, FnCallExpr, Position, Stmt};
use std::collections::BTreeMap;
use sw_script::{Checked, Safe, Value};
use sw_script_api::TextPlace;

/// The function that declares them.
const SAFE: &str = "safe";
/// What it takes.
const TAKES: &str = "`safe` takes one map, written out: `safe(#{ \"pw0.plug.vbus_mode\": \"ForceOff\" })`";
/// Why a value is refused that is not one.
const LITERAL: &str =
    "a value in `safe` is written out, such as `\"ForceOff\"`, `false` or `q(\"3.3 V\")`: it is read without running the script";
/// The place of what has none.
const START: TextPlace = TextPlace { line: 1, column: 1 };

/// Adds to `checked` the values that `body`, with `functions`, declares, and what is wrong with where or how it does.
pub fn read(body: &[Stmt], functions: &[Function], is_program: bool, checked: &mut Checked) {
    // a script may have a function of its own with that name
    let is_own = |function: &Function| function.name == SAFE && function.heads.iter().any(|head| head.params.len() == 1);
    if functions.iter().any(is_own) {
        return;
    }
    let calls = calls(body, functions);
    let first = body.first().and_then(called).map(|(_, at)| at);
    let mut wrong = |at: Position, message: &str| checked.findings.push(error_at(Some(place(at).unwrap_or(START)), message.to_owned()));
    let mut declared = None;
    for (number, (at, call)) in calls.into_iter().enumerate() {
        if !is_program {
            wrong(at, "only a program declares safe values: an analysis and a decoder set nothing");
        } else if number > 0 {
            wrong(at, "`safe` stands once: put all values into the first one");
        } else if first != Some(at) {
            wrong(at, "`safe` comes first in the script, before anything else is done");
        } else {
            declared = Some((at, call));
        }
    }
    let Some((at, call)) = declared else { return };
    let [map] = call.args.as_slice() else { return wrong(at, TAKES) };
    let Some(entries) = entries(map, at) else { return wrong(at, TAKES) };
    for (at, path, value) in entries {
        match value {
            Ok(value) => checked.safe.push(Safe { at, path, value }),
            Err(message) => checked.findings.push(error_at(Some(at), message)),
        }
    }
}

/// `statement` as a call of [SAFE], with its place.
fn called(statement: &Stmt) -> Option<(&FnCallExpr, Position)> {
    let (call, at) = match statement {
        Stmt::FnCall(call, at) => (&**call, *at),
        Stmt::Expr(expr) => match &**expr {
            Expr::FnCall(call, at) => (&**call, *at),
            _ => return None,
        },
        _ => return None,
    };
    (call.name == SAFE).then_some((call, at))
}

/// Every call of [SAFE], by place.
fn calls(body: &[Stmt], functions: &[Function]) -> BTreeMap<Position, FnCallExpr> {
    let mut calls = BTreeMap::new();
    each(body, functions, |node| {
        let (call, at) = match node {
            ASTNode::Stmt(Stmt::FnCall(call, at)) | ASTNode::Expr(Expr::FnCall(call, at)) => (call, *at),
            _ => return,
        };
        if call.name == SAFE {
            calls.insert(at, (**call).clone());
        }
    });
    calls
}

/// An entry of the map: its place, its key and its value, or what is wrong with that.
type Entry = (TextPlace, String, Result<Value, String>);

/// The entries of `map`, the argument of the call at `at`; `None` when it is no map that is written out.
fn entries(map: &Expr, at: Position) -> Option<Vec<Entry>> {
    if let Expr::Map(parts, _) = map {
        let entry = |(key, value): &(rhai::Ident, Expr)| (place(key.pos).unwrap_or(START), key.name.to_string(), literal(value));
        return Some(parts.0.iter().map(entry).collect());
    }
    let Expr::DynamicConstant(value, _) = map else { return None };
    let Ok(Value::Map(fields)) = from_script(value) else { return None };
    let at = place(at).unwrap_or(START);
    Some(fields.into_iter().map(|(path, value)| (at, path, Ok(value))).collect())
}

/// The value `expr` writes out.
fn literal(expr: &Expr) -> Result<Value, String> {
    match expr {
        Expr::Unit(_) => Ok(Value::Unit),
        Expr::BoolConstant(flag, _) => Ok(Value::Flag(*flag)),
        Expr::IntegerConstant(number, _) => Ok(Value::Integer(*number)),
        Expr::FloatConstant(number, _) => Ok(Value::Float(**number)),
        Expr::StringConstant(text, _) => Ok(Value::Text(text.to_string())),
        Expr::DynamicConstant(value, _) => from_script(value),
        Expr::Array(values, _) => values.iter().map(literal).collect::<Result<_, _>>().map(Value::List),
        Expr::Map(parts, _) => fields(&parts.0).map(Value::Map),
        Expr::FnCall(call, _) => of_call(call),
        _ => Err(LITERAL.to_owned()),
    }
}

/// The fields of a map that is written out.
fn fields(parts: &[(rhai::Ident, Expr)]) -> Result<Vec<(String, Value)>, String> {
    parts.iter().map(|(key, value)| Ok((key.name.to_string(), literal(value)?))).collect()
}

/// The value of the two calls that count as written out: `q("5 V")` and a minus sign.
fn of_call(call: &FnCallExpr) -> Result<Value, String> {
    match (call.name.as_str(), call.args.as_slice()) {
        ("q", [Expr::StringConstant(text, _)]) => quantity(text).map(Value::Quantity),
        ("-", [number]) => match literal(number)? {
            Value::Integer(number) => number.checked_neg().map(Value::Integer).ok_or_else(|| LITERAL.to_owned()),
            Value::Float(number) => Ok(Value::Float(-number)),
            _ => Err(LITERAL.to_owned()),
        },
        _ => Err(LITERAL.to_owned()),
    }
}
