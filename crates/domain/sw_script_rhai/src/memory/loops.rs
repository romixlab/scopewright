//! What the loops of a text write, so that a look in a loop walks only what the loop can change.
//!
//! An outermost loop runs once in a call of its function: what it does not write stays as it is from its first turn to
//! its last. A look is named after the outermost loop it is in, and a function starts with a look outside of all loops.

use super::place;
use rhai::{AST, ASTNode, Expr, FnCallExpr, Stmt};
use std::collections::{BTreeMap, BTreeSet};

/// A line and a column.
pub type At = (u32, u32);

/// Longest line whose columns Rhai tells apart.
const COLUMNS_MAX: usize = 65_535;

/// The names of variables in one outermost loop.
#[derive(Debug, Default)]
struct Names {
    /// Those it may change: defined, assigned, captured, given first to a function or a method called on them.
    written: BTreeSet<String>,
    /// Those a `let` in its body defines, and none outside of loops.
    defined: BTreeSet<String>,
}

/// The outermost loops of a text. Each has a number from 1; 0 is outside of them.
#[derive(Debug, Default)]
pub struct Loops {
    /// What the name of a look starts with; the number of its loop follows.
    prefix: String,
    names: Vec<Names>,
}

impl Loops {
    /// The loop a look called `name` is in; `None` for a variable of the text.
    // spirit-level: allow(exact-units-plain-number) the number of a loop, compared and used as its place
    pub fn of_look(&self, name: &str) -> Option<usize> {
        name.strip_prefix(&self.prefix).map(|number| number.parse().unwrap_or(0))
    }

    /// Whether only the body of the loop `number` has a `let` for `name`.
    // spirit-level: allow(exact-units-plain-number) the number of a loop, compared and used as its place
    pub fn defines(&self, number: usize, name: &str) -> bool {
        self.of(number).is_some_and(|names| names.defined.contains(name))
    }

    /// Whether the variable `name` from before the loop `number` stays as it is while that runs.
    // spirit-level: allow(exact-units-plain-number) the number of a loop, compared and used as its place
    pub fn keeps(&self, number: usize, name: &str) -> bool {
        self.of(number).is_some_and(|names| !names.written.contains(name))
    }

    fn of(&self, number: usize) -> Option<&Names> {
        self.names.get(number.checked_sub(1)?)
    }
}

/// Where a node of the tree is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// In no loop.
    Outside,
    /// In a loop, or its own head.
    Loop,
    /// In the body of a loop, after its first look.
    Body,
}

impl Part {
    fn inside(is_inside: bool) -> Self {
        if is_inside { Self::Loop } else { Self::Outside }
    }
}

/// What the tree of a text tells the memory watch.
#[derive(Default)]
pub struct Found {
    /// The opening braces of loops (`true`) and functions.
    pub braces: BTreeMap<At, bool>,
    /// Whether a closure captures.
    pub captures: bool,
    /// By its opening brace, where a function (0) or an outermost loop ends, and its number.
    pub parts: BTreeMap<At, (At, usize)>,
    names: Vec<Names>,
    /// Names with a `let` outside of the bodies of loops.
    loose: BTreeSet<String>,
    /// Where the functions start whose body is one expression without braces.
    bare: BTreeSet<At>,
    is_in_bare: bool,
    /// Whether a function without braces holds statements: a look in it cannot be told from one around it.
    is_mixed: bool,
}

impl Found {
    /// Reads `ast`, the tree of `text`.
    pub fn read(text: &str, ast: &AST) -> Self {
        let mut found = Self::default();
        for function in ast.iter_fn_def() {
            match (place(function.body.start_position()), place(function.body.end_position())) {
                (Some(from), Some(to)) => {
                    found.braces.insert(from, false);
                    found.parts.insert(from, (to, 0));
                }
                (Some(from), None) => {
                    found.bare.insert(from);
                }
                (None, _) => found.is_mixed = true,
            }
        }
        ast.walk(&mut |path: &[ASTNode<'_>]| {
            found.node(path);
            true
        });
        if found.is_mixed || text.lines().any(|line| line.len() >= COLUMNS_MAX) {
            // every look counts as outside of loops: it walks what it must
            found.parts.clear();
        }
        found
    }

    /// The loops, for looks whose names start with `prefix`.
    pub fn loops(&mut self, prefix: String) -> Loops {
        let mut names = std::mem::take(&mut self.names);
        for names in &mut names {
            names.defined.retain(|name| !self.loose.contains(name));
        }
        Loops { prefix, names }
    }

    fn node(&mut self, path: &[ASTNode<'_>]) {
        let Some((node, around)) = path.split_last() else { return };
        let outermost = around.iter().position(is_loop);
        match node {
            ASTNode::Stmt(statement) => {
                self.bare(statement, around.is_empty());
                // its header runs before its first look
                let is_in_body = outermost.is_some_and(|at| !matches!(path.get(at + 1), Some(ASTNode::Expr(_))));
                if is_loop(node) {
                    self.brace(statement, outermost.is_none());
                }
                let part = Part::inside(outermost.is_some() || is_loop(node));
                self.statement(statement, if is_in_body { Part::Body } else { part });
                if let Stmt::BreakLoop(Some(value), ..) = statement {
                    // Rhai's walk passes over it
                    value.walk(&mut path.to_vec(), &mut |path: &[ASTNode<'_>]| {
                        self.node(path);
                        true
                    });
                }
            }
            ASTNode::Expr(Expr::FnCall(call, _)) => self.given(call, Part::inside(outermost.is_some())),
            ASTNode::Expr(Expr::MethodCall(..)) => {
                // of `a[b.pop()]` both: the call stands in the chain of `a` too
                for node in around.iter().rev() {
                    let ASTNode::Expr(chain @ (Expr::Dot(..) | Expr::Index(..))) = node else {
                        break;
                    };
                    self.writes(Some(chain), Part::inside(outermost.is_some()));
                }
            }
            _ => {}
        }
    }

    /// Notes whether a function without braces is more than an expression.
    fn bare(&mut self, statement: &Stmt, is_first: bool) {
        if is_first {
            self.is_in_bare = place(statement.position()).is_some_and(|at| self.bare.contains(&at));
        }
        let is_plain = matches!(statement, Stmt::Expr(..) | Stmt::FnCall(..) | Stmt::Return(..) | Stmt::Noop(..));
        let is_expression = is_first && is_plain;
        self.is_mixed |= self.is_in_bare && !is_expression && !matches!(statement, Stmt::Share(..));
    }

    /// Notes the braces of the loop `statement`.
    fn brace(&mut self, statement: &Stmt, is_outermost: bool) {
        let body = match statement {
            Stmt::While(parts, _) | Stmt::Do(parts, ..) => &parts.body,
            Stmt::For(parts, _) => &parts.2.body,
            _ => return,
        };
        if is_outermost {
            self.names.push(Names::default());
        }
        // an empty loop adds nothing
        let Some(from) = place(body.position()).filter(|_| !body.is_empty()) else {
            return;
        };
        self.braces.insert(from, true);
        if let Some(to) = place(body.end_position()).filter(|_| is_outermost) {
            self.parts.insert(from, (to, self.names.len()));
        }
    }

    /// Notes what `statement`, which is in `part`, writes by itself.
    fn statement(&mut self, statement: &Stmt, part: Part) {
        match statement {
            Stmt::Var(parts, ..) => self.defines(&parts.0.name, part),
            Stmt::For(parts, _) => {
                for variable in std::iter::once(&parts.0).chain(&parts.1) {
                    self.defines(&variable.name, part);
                }
            }
            Stmt::TryCatch(parts, _) => self.writes(Some(&parts.expr), part),
            Stmt::Assignment(parts) => self.writes(Some(&parts.1.lhs), part),
            Stmt::FnCall(call, _) => self.given(call, part),
            Stmt::Share(shared) => {
                self.captures = true;
                for (variable, _) in shared.iter() {
                    self.written(&variable.name, part);
                }
            }
            _ => {}
        }
    }

    fn defines(&mut self, name: &str, part: Part) {
        self.written(name, part);
        match self.names.last_mut().filter(|_| part == Part::Body) {
            Some(names) => names.defined.insert(name.to_owned()),
            None => self.loose.insert(name.to_owned()),
        };
    }

    /// Notes the variable `call` may write: Rhai hands over the first argument by reference when it is a variable
    /// alone, and a copy of anything else, `list[0]` too. No operator writes.
    fn given(&mut self, call: &FnCallExpr, part: Part) {
        if let Some(Expr::Variable(variable, ..)) = call.args.first().filter(|_| call.op_token.is_none()) {
            self.written(&variable.1, part);
        }
    }

    /// Notes that the variable `target` starts with is written.
    fn writes(&mut self, target: Option<&Expr>, part: Part) {
        let mut target = target;
        while let Some(expr) = target {
            target = match expr {
                Expr::Variable(variable, ..) => {
                    self.written(&variable.1, part);
                    None
                }
                Expr::Dot(parts, ..) | Expr::Index(parts, ..) => Some(&parts.lhs),
                _ => None,
            };
        }
    }

    fn written(&mut self, name: &str, part: Part) {
        if let Some(names) = self.names.last_mut().filter(|_| part != Part::Outside) {
            names.written.insert(name.to_owned());
        }
    }
}

fn is_loop(node: &ASTNode<'_>) -> bool {
    matches!(node, ASTNode::Stmt(Stmt::While(..) | Stmt::Do(..) | Stmt::For(..)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script::Limits;

    fn read(text: &str) -> (Found, Loops) {
        let ast = crate::engine::engine(&Limits::default()).compile(text).expect("it compiles");
        let mut found = Found::read(text, &ast);
        let loops = found.loops("look".to_owned());
        (found, loops)
    }

    #[test]
    fn a_loop_keeps_what_it_only_reads() {
        let (_, loops) = read(
            "let a = [0]; let b = [0]; let c = [0]; let d = [0]; let e = [0]; let f = [0]; let g = [0]; let h = 0;
             for i in 0..3 {
                 a[0] = 1;
                 b[0].push(1);
                 push(c, 1);
                 while i > 5 { d = []; break e.pop(); }
                 let n = g.len();
                 let x = f[i] + f[0];
                 print(f[g.len()]);
                 let y = h + 1;
             }",
        );
        for written in ["a", "b", "c", "d", "e", "g", "i", "x", "y"] {
            assert!(!loops.keeps(1, written), "{written} may change");
        }
        for read in ["f", "h"] {
            assert!(loops.keeps(1, read), "{read} is read alone");
        }
        assert!(!loops.keeps(0, "f"), "outside of loops nothing is kept");
    }

    #[test]
    fn a_captured_variable_is_not_kept() {
        let (found, loops) = read("let a = [0]; loop { let f = || a.push(1); f.call(); }");
        assert!(found.captures && !loops.keeps(1, "a"));
    }

    #[test]
    fn a_let_is_of_a_loop_when_its_name_is_nowhere_outside() {
        let (_, loops) = read("let x = 1; loop { let x = 2; let y = 3; } loop { let y = 4; let z = 5; }");
        assert!(!loops.defines(1, "x"), "it could be the first");
        assert!(loops.defines(1, "y") && loops.defines(2, "y"), "the look at the start of a loop tells which");
        assert!(!loops.defines(1, "z") && loops.defines(2, "z"));
    }

    #[test]
    fn a_function_without_braces_that_holds_statements_mixes_the_looks() {
        assert!(!read("loop { let f = |x| x + 1; }").0.parts.is_empty(), "an expression has no look");
        assert!(read("loop { let f = |x| if x { print(1); print(2); }; }").0.parts.is_empty());
    }
}
