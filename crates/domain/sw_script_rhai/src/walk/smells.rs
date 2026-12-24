//! What a text means, when that is hardly what was meant.

use super::scan::Scan;
use super::text::FunctionIndex;
use super::words::is_changing;
use rhai::{Expr, FnCallExpr, Position};

/// Operators on bits, which bind weaker than a comparison.
const BITS: [&str; 3] = ["&", "|", "^"];
/// Comparisons.
const COMPARISONS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];
/// Most links of a chain a message shows.
const LINKS_MAX: usize = 8;

/// The two sides of `expr`, when it is a comparison.
fn compared(expr: &Expr) -> Option<(&str, &Expr, &Expr)> {
    let Expr::FnCall(call, _) = expr else { return None };
    let [left, right] = call.args.as_slice() else { return None };
    (call.op_token.is_some() && COMPARISONS.contains(&call.name.as_str())).then_some((call.name.as_str(), left, right))
}

fn is_number(expr: &Expr) -> bool {
    matches!(expr, Expr::IntegerConstant(..))
}

/// `expr` as a message shows it: a name, a number or a chain of names.
fn shown(expr: &Expr) -> String {
    match expr {
        Expr::Variable(name, ..) => name.1.to_string(),
        Expr::IntegerConstant(number, _) => number.to_string(),
        Expr::ThisPtr(_) => "this".to_owned(),
        Expr::Dot(..) => names(expr).unwrap_or_else(|| "…".to_owned()),
        _ => "…".to_owned(),
    }
}

/// `expr` as it is written, when it is a short chain of names alone.
fn names(expr: &Expr) -> Option<String> {
    let Expr::Dot(first, ..) = expr else { return None };
    let mut text = match &first.lhs {
        start @ (Expr::Variable(..) | Expr::ThisPtr(_)) => shown(start),
        _ => return None,
    };
    let mut rest = &first.rhs;
    for _ in 0..LINKS_MAX {
        let (this, after) = match rest {
            Expr::Dot(next, ..) => (&next.lhs, Some(&next.rhs)),
            this => (this, None),
        };
        let Expr::Property(name, _) = this else { return None };
        text.push('.');
        text.push_str(&name.2);
        match after {
            Some(after) => rest = after,
            None => return Some(text),
        }
    }
    None
}

impl Scan<'_> {
    /// Warns when `call`, an operator at `at`, takes a comparison where a number was meant: `a & 1 != 0`.
    pub fn precedence(&mut self, call: &FnCallExpr, at: Position) {
        let [left, right] = call.args.as_slice() else { return };
        let bits = call.name.as_str();
        if !self.is_noting() || !BITS.contains(&bits) {
            return;
        }
        let (means, write) = match (compared(left), compared(right)) {
            (None, Some((sign, near, far))) if is_number(near) || is_number(left) => {
                if self.lines.opens_between(at, near.start_position()) {
                    return;
                }
                let (a, b, c) = (shown(left), shown(near), shown(far));
                (format!("{a} {bits} ({b} {sign} {c})"), format!("({a} {bits} {b}) {sign} {c}"))
            }
            (Some((sign, far, near)), None) if is_number(near) || is_number(right) => {
                if self.lines.closes_before(at) {
                    return;
                }
                let (a, b, c) = (shown(far), shown(near), shown(right));
                (format!("({a} {sign} {b}) {bits} {c}"), format!("{a} {sign} ({b} {bits} {c})"))
            }
            _ => return,
        };
        self.warning(at, format!("this means `{means}`: write `{write}`"));
    }

    /// Warns when `call` changes its first argument and that is a copy: `push(this.rest, 1)`. `own` are the functions
    /// of the text it calls; what one of them gives back may be the changed value, so only a call that `is_alone` counts.
    pub fn copies(&mut self, call: &FnCallExpr, at: Position, own: &[FunctionIndex], is_alone: bool) {
        let Some(first) = call.args.first().filter(|_| self.is_noting()) else {
            return;
        };
        let name = call.name.as_str();
        let chain = names(first);
        if own.is_empty() {
            if let Some(chain) = chain.filter(|_| is_changing(name)) {
                let rest = if call.args.len() > 1 { ".." } else { "" };
                self.warning(at, format!("`{name}` gets a copy: write `{chain}.{name}({rest})`"));
            }
            return;
        }
        let functions = self.functions;
        let changes = |index: &&FunctionIndex| {
            let param = functions[index.get()].params.first();
            param.is_some_and(|param| self.changed.contains(&(index.scope(), param.clone())))
        };
        let Some(index) = own.iter().find(changes).filter(|_| is_alone) else {
            return;
        };
        let target = match first {
            Expr::Variable(..) => Some(shown(first)),
            _ => chain,
        };
        if let (Some(target), Some(param)) = (target, functions[index.get()].params.first()) {
            let rest = if call.args.len() > 1 { ".." } else { "" };
            let message = format!("`{name}` gets a copy: write `{target}.{name}({rest})`, and `this` for `{param}` in `{name}`");
            self.warning(at, message);
        }
    }
}
