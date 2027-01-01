//! What a name of a text stands for where it stands: a variable of the script, or what the app has under that name.
//!
//! A name the script binds itself wins over an area and a device within its scope, as the engine has it. Where a place may
//! be reached with the variable and without it, the name means both, so the list of the text names what either does.

use super::text::Function;
use super::texts::each;
use rhai::{ASTNode, Expr, FnPtr, Stmt};
use std::collections::{BTreeMap, BTreeSet};

/// The function that ties captured variables to a closure.
pub const CURRY: &str = "curry";

/// What a name may stand for at one place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Meaning {
    /// A variable of the script.
    pub is_own: bool,
    /// A function of the script.
    pub is_function: bool,
    /// What the app, or nobody, has under that name.
    pub is_free: bool,
}

impl Meaning {
    /// A variable and nothing else.
    fn own() -> Self {
        Self { is_own: true, ..Self::default() }
    }

    fn or(self, other: Self) -> Self {
        Self {
            is_own: self.is_own || other.is_own,
            is_function: self.is_function || other.is_function,
            is_free: self.is_free || other.is_free,
        }
    }

    /// Whether it is what the app has, in any case.
    pub fn is_only_free(self) -> bool {
        self.is_free && !self.is_own && !self.is_function
    }
}

/// A closure where it is made: the variables around it that it captures.
struct Capture {
    /// The scope it is made in: 0 for the text outside functions, then one for each function.
    scope: usize,
    /// The closure.
    of: usize,
    /// Each name with whether the parser found where it is made.
    names: Vec<(String, bool)>,
}

/// What the names of a text stand for.
pub struct Names<'a> {
    functions: &'a [Function],
    /// The names of the functions.
    of_functions: BTreeSet<&'a str>,
    /// By function, the parameters that are variables it captured, with what they stood for around it.
    captured: Vec<BTreeMap<String, Meaning>>,
    /// Each name some place of the text makes a variable of, when a function sees the variables of its caller: `f!()`.
    of_callers: BTreeSet<String>,
}

impl<'a> Names<'a> {
    /// The names of a text with `functions` and `body` outside them; `is_app` says whether the app has one.
    pub fn new(body: &[Stmt], functions: &'a [Function], is_app: impl Fn(&str) -> bool) -> Self {
        let mut names = Self {
            functions,
            of_functions: functions.iter().map(|function| function.name.as_str()).collect(),
            captured: vec![BTreeMap::new(); functions.len()],
            of_callers: BTreeSet::new(),
        };
        let bodies = functions.iter().map(|function| function.body.as_slice());
        let captures: Vec<_> = std::iter::once(body)
            .chain(bodies)
            .enumerate()
            .flat_map(|(scope, body)| names.captures(scope, body))
            .collect();
        for capture in &captures {
            let empty = capture.names.iter().map(|(name, _)| (name.clone(), Meaning::default()));
            names.captured[capture.of].extend(empty);
        }
        if is_open(body, functions) {
            names.of_callers = names.made(body);
        }
        // a closure in a closure captures what the outer one did: each round goes one deeper
        while names.hand_in(&captures, &is_app) {}
        names
    }

    /// The closures made in `body`, which is `scope`.
    fn captures(&self, scope: usize, body: &[Stmt]) -> Vec<Capture> {
        let mut found = Vec::new();
        each(body, &[], |node| {
            let Some((name, captured)) = closure(node) else { return };
            let names: Vec<_> = captured
                .iter()
                .filter_map(|outer| match outer {
                    Expr::Variable(name, ..) => Some((name.1.to_string(), name.0.is_some())),
                    _ => None,
                })
                .collect();
            let of = self.functions.iter().enumerate().filter(|(_, function)| function.name == name);
            found.extend(of.map(|(of, _)| Capture { scope, of, names: names.clone() }));
        });
        found
    }

    /// Gives each closure of `captures` what its names stand for around it. Gives whether that was new for one.
    fn hand_in(&mut self, captures: &[Capture], is_app: impl Fn(&str) -> bool) -> bool {
        let mut is_new = false;
        for capture in captures {
            for (name, is_found) in &capture.names {
                let around = self.meaning(capture.scope, name, *is_found);
                // only what the app has stays what it is: the closure holds the value of any other
                let held = Meaning {
                    is_own: around.is_own || around.is_function || (around.is_free && !is_app(name)),
                    is_function: false,
                    is_free: around.is_free && is_app(name),
                };
                let known = self.captured[capture.of].entry(name.clone()).or_default();
                let all = known.or(held);
                is_new |= all != *known;
                *known = all;
            }
        }
        is_new
    }

    /// The names of all variables of the text, with `body` outside its functions. One a closure captured is made elsewhere.
    fn made(&self, body: &[Stmt]) -> BTreeSet<String> {
        let params = self.functions.iter().zip(&self.captured);
        let params = params.flat_map(|(function, captured)| function.names.iter().filter(|name| !captured.contains_key(*name)));
        let mut made: BTreeSet<String> = params.cloned().collect();
        each(body, self.functions, |node| match node {
            ASTNode::Stmt(Stmt::Var(parts, ..)) => {
                made.insert(parts.0.name.to_string());
            }
            ASTNode::Stmt(Stmt::For(parts, _)) => {
                made.insert(parts.0.name.to_string());
                made.extend(parts.1.iter().map(|counter| counter.name.to_string()));
            }
            ASTNode::Stmt(Stmt::TryCatch(flow, _)) => {
                if let Expr::Variable(name, ..) = &flow.expr {
                    made.insert(name.1.to_string());
                }
            }
            _ => {}
        });
        made
    }

    /// What `name` stands for in `scope`; `is_found` says whether the parser found where it is made.
    pub fn meaning(&self, scope: usize, name: &str, is_found: bool) -> Meaning {
        if is_found {
            return Meaning::own();
        }
        let outside = self.outside(name);
        let Some(index) = scope.checked_sub(1).filter(|index| self.functions[*index].names.contains(name)) else {
            return outside;
        };
        // the parser adds what a closure captured to its parameters, and finds no place where it is made
        let param = self.captured[index].get(name).copied().unwrap_or_else(Meaning::own);
        // of several functions looked at as one, some may have no such parameter
        let is_param_of_all = self.functions[index].heads.iter().all(|head| head.params.iter().any(|param| param == name));
        if is_param_of_all { param } else { param.or(outside) }
    }

    /// What `name` stands for where no variable around it has it.
    fn outside(&self, name: &str) -> Meaning {
        let is_function = self.of_functions.contains(name);
        Meaning {
            is_own: self.of_callers.contains(name),
            is_function,
            is_free: !is_function,
        }
    }
}

/// The closure that `node` makes, by its name, and the variables it captures.
fn closure<'n>(node: &'n ASTNode<'_>) -> Option<(String, &'n [Expr])> {
    let ASTNode::Expr(Expr::FnCall(call, _)) = node else { return None };
    let (CURRY, [Expr::DynamicConstant(value, _), captured @ ..]) = (call.name.as_str(), call.args.as_slice()) else {
        return None;
    };
    let pointer = value.read_lock::<FnPtr>()?;
    Some((pointer.fn_name().to_owned(), captured))
}

/// Whether a function of the text sees the variables of its caller: `f!()`.
fn is_open(body: &[Stmt], functions: &[Function]) -> bool {
    let mut is_open = false;
    each(body, functions, |node| {
        if let ASTNode::Stmt(Stmt::FnCall(call, _)) | ASTNode::Expr(Expr::FnCall(call, _)) = node {
            is_open |= call.capture_parent_scope;
        }
    });
    is_open
}
