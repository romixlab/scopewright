//! Calls that a text does not have, such as `line.remove(0)`: found where the value before the dot is surely a text.
//!
//! A name counts as a text only when everything the script gives to any variable of that name is one. So a doubt never
//! gives a finding.

use super::text::Function;
use rhai::{ASTNode, Expr, FnCallExpr, Position, Stmt};
use std::collections::{BTreeMap, BTreeSet};

/// Functions of a list, a map or bytes that no text has, whatever they get.
const NOT_OF_TEXT: [&str; 21] = [
    "all",
    "dedup",
    "drain",
    "extract",
    "filter",
    "find_map",
    "insert",
    "keys",
    "map",
    "push",
    "reduce",
    "reduce_rev",
    "retain",
    "reverse",
    "shift",
    "some",
    "sort",
    "splice",
    "take_lines",
    "take_until",
    "values",
];
/// The function that takes a text or a letter out of a text, and an element by its place only out of a list.
const REMOVE: &str = "remove";
/// Functions that give back a text, whatever they get.
const GIVES_TEXT: [&str; 6] = ["hex", "sub_string", "text", "to_lower", "to_string", "to_upper"];

/// Whether `call` gives back a text; `has_own` says that the script has a function of its own with that name.
fn gives_text(call: &FnCallExpr, has_own: bool) -> bool {
    !has_own && GIVES_TEXT.contains(&call.name.as_str())
}

/// What the script gives to its variables, by their names.
#[derive(Default)]
struct Names {
    /// What each name is made with or set to.
    given: BTreeMap<String, Vec<Expr>>,
    /// Names that hold something unseen: a parameter, an element of a loop, a caught error.
    unseen: BTreeSet<String>,
    /// The functions of the script.
    own: BTreeSet<String>,
}

impl Names {
    /// Notes that the variable `name` gets `value`.
    fn gives(&mut self, name: &str, value: &Expr) {
        self.given.entry(name.to_owned()).or_default().push(value.clone());
    }

    /// Notes what `statement` gives to a name.
    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Var(parts, ..) => self.gives(&parts.0.name, &parts.1),
            Stmt::Assignment(parts) => {
                // whatever is added to a text gives a text
                if let Expr::Variable(name, ..) = &parts.1.lhs
                    && !parts.0.is_op_assignment()
                {
                    self.gives(&name.1, &parts.1.rhs);
                }
            }
            Stmt::For(parts, _) => {
                self.unseen.insert(parts.0.name.to_string());
                self.unseen.extend(parts.1.iter().map(|counter| counter.name.to_string()));
            }
            Stmt::TryCatch(flow, _) => {
                if let Expr::Variable(name, ..) = &flow.expr {
                    self.unseen.insert(name.1.to_string());
                }
            }
            _ => {}
        }
    }

    /// Whether `expr` is a text for sure, while the names in `texts` are.
    fn is_text(&self, expr: &Expr, texts: &BTreeSet<&str>) -> bool {
        match expr {
            Expr::StringConstant(..) | Expr::InterpolatedString(..) => true,
            // where the parser found no variable, the name may be one of the app
            Expr::Variable(name, ..) => name.0.is_some() && texts.contains(name.1.as_str()),
            Expr::FnCall(call, _) => gives_text(call, self.own.contains(call.name.as_str())),
            Expr::Dot(both, ..) => match &both.rhs {
                Expr::MethodCall(call, _) => gives_text(call, self.own.contains(call.name.as_str())) && self.is_text(&both.lhs, texts),
                _ => false,
            },
            _ => false,
        }
    }

    /// The names that hold nothing but texts: first all that are given something, less each that is given another value.
    fn texts(&self) -> BTreeSet<&str> {
        let seen = self.given.keys().filter(|name| !self.unseen.contains(*name));
        let mut texts: BTreeSet<&str> = seen.map(String::as_str).collect();
        loop {
            let is_kept = |name: &&str| self.given[*name].iter().all(|given| self.is_text(given, &texts));
            let kept: BTreeSet<&str> = texts.iter().copied().filter(is_kept).collect();
            if kept.len() == texts.len() {
                return kept;
            }
            texts = kept;
        }
    }
}

/// Calls `on` for each statement and expression of `body` and of `functions`.
pub fn each(body: &[Stmt], functions: &[Function], mut on: impl FnMut(&ASTNode<'_>)) {
    for statement in body.iter().chain(functions.iter().flat_map(|function| &function.body)) {
        statement.walk(&mut Vec::new(), &mut |path: &[ASTNode<'_>]| {
            path.last().into_iter().for_each(&mut on);
            true
        });
    }
}

/// What is wrong with `call` on a text, in words; `None` when a text may have it.
fn wrong(call: &FnCallExpr) -> Option<String> {
    let name = call.name.as_str();
    let by_place = name == REMOVE && matches!(call.args.as_slice(), [Expr::IntegerConstant(..)]);
    let hint = "`sub_string(from)` gives a text from a letter on";
    (by_place || NOT_OF_TEXT.contains(&name)).then(|| {
        let what = if by_place { " that takes a place" } else { "" };
        format!("a text has no `{name}`{what}: {hint}")
    })
}

/// The calls in `body` and `functions` that a text does not have, each with its place and what is wrong with it.
pub fn calls_no_text_has(body: &[Stmt], functions: &[Function]) -> Vec<(Position, String)> {
    let mut names = Names::default();
    for function in functions {
        names.own.insert(function.name.clone());
        names.unseen.extend(function.names.iter().cloned());
    }
    each(body, functions, |node| {
        if let ASTNode::Stmt(statement) = node {
            names.statement(statement);
        }
    });
    let texts = names.texts();
    let mut found = Vec::new();
    each(body, functions, |node| {
        let ASTNode::Expr(Expr::Dot(both, ..)) = node else { return };
        // the call that comes first after the text: `text.remove(0)`, also with more behind it
        let next = match &both.rhs {
            Expr::Dot(next, ..) | Expr::Index(next, ..) => &next.lhs,
            only => only,
        };
        if let Expr::MethodCall(call, at) = next
            && !names.own.contains(call.name.as_str())
            && names.is_text(&both.lhs, &texts)
            && let Some(wrong) = wrong(call)
        {
            found.push((*at, wrong));
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::engine;
    use crate::walk::text::functions;
    use sw_script::Limits;

    fn found(text: &str) -> Vec<String> {
        let ast = engine(&Limits::default()).compile(text).expect("it is right");
        calls_no_text_has(ast.statements(), &functions(&ast)).into_iter().map(|(_, wrong)| wrong).collect()
    }

    #[test]
    fn a_call_no_text_has_is_found_through_variables() {
        let place = "a text has no `remove` that takes a place: `sub_string(from)` gives a text from a letter on";
        assert_eq!(found("let line = \"abc\"; line.remove(0);"), [place]);
        assert_eq!(found("let a = `${1}`; let b = a; b += \"c\"; print(b.remove(0));"), [place]);
        assert_eq!(found("fn cut() { let a = text(1); a.push(\"b\") } cut();").len(), 1, "in a function");
    }

    #[test]
    fn a_doubt_gives_no_finding() {
        for text in [
            "let line = \"abc\"; line.remove(\"a\");",
            "let line = \"abc\"; line = [1]; line.remove(0);",
            "let line = [1]; line.remove(0);",
            "fn cut(line) { line.remove(0) } let line = \"a\"; cut([1]);",
            "for line in [[1]] { line.remove(0); }",
            "fn push(x) { x } let line = \"a\"; line.push(1);",
            "{ let line = \"a\"; } line.push(1);",
        ] {
            assert!(found(text).is_empty(), "{text}");
        }
    }

    /// The names are held to the engine: one it gives to texts after an update must not be called wrong.
    #[test]
    fn no_text_has_the_functions_of_the_list() {
        let engine = engine(&Limits::default());
        let values = [
            "",
            "0",
            "\"a\"",
            "'a'",
            "[1]",
            "|x| x",
            "0, 1",
            "0, \"a\"",
            "0, 'a'",
            "|x, y| x, 0",
            "0, 1, [1]",
        ];
        let calls = NOT_OF_TEXT.iter().flat_map(|name| values.map(|given| format!("{name}({given})")));
        for call in calls.chain([format!("{REMOVE}(0)")]) {
            let ran = engine.eval::<rhai::Dynamic>(&format!("let line = \"abc\"; line.{call}"));
            let error = ran.expect_err(&call);
            assert!(matches!(*error, rhai::EvalAltResult::ErrorFunctionNotFound(..)), "{call}: {error}");
        }
    }
}
