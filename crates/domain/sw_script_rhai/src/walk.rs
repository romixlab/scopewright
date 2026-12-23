//! The check of a text: what it names, read from its syntax tree without running it.
//!
//! A chain of names from an area or a device names a command. A call the walk cannot name counts as a destructive one:
//! the person is told, and the gate asks when it comes.

use crate::engine::{engine, place};
use crate::node::root;
use crate::{analyse, decode};
use rhai::{ASTFlags, ASTNode, Expr, Position, Stmt};
use sw_api_types::Effects;
use sw_script::table::ANY_INDEX;
use sw_script::{Checked, Limits, Named, Noted, Table};
use sw_script_api::{ScriptUse, Severity, TextPlace};

/// How the engine names a closure.
const FN_ANONYMOUS: &str = "anon$";

/// One link of a chain.
enum Link<'a> {
    /// `.name`
    Name(&'a str, Position),
    /// `.name(..)`
    Call(&'a str, Position),
    /// `[index]`; `None` for one known only when it runs.
    Index(Option<i64>),
}

/// Checks `text` as `used_as` against `table`.
pub fn check(text: &str, used_as: ScriptUse, table: &Table) -> Checked {
    let mut checked = Checked::default();
    let ast = match engine(&Limits::default()).compile(text) {
        Ok(ast) => ast,
        Err(error) => {
            checked.findings.push(error_at(place(error.position()), error.err_type().to_string()));
            return checked;
        }
    };
    let needed = match used_as {
        ScriptUse::Analysis => Some((analyse::ANALYSE, "an analysis has a function `analyse(input, settings)`")),
        ScriptUse::Decoder => Some((decode::FEED, "a decoder has a function `feed(chunk, out)`")),
        _ => None,
    };
    if let Some((name, message)) = needed
        && !decode::functions(&ast).iter().any(|function| function == name)
    {
        checked.findings.push(error_at(None, message.to_owned()));
    }
    // a closure has the names it captured as parameters, the app's own among them
    for function in ast.iter_functions().filter(|function| !function.name.starts_with(FN_ANONYMOUS)) {
        for name in function.params.iter().filter(|name| root(name, table).is_some()) {
            checked.findings.push(taken(name, None));
        }
    }
    ast.walk(&mut |path| {
        look(path, table, &mut checked);
        true
    });
    checked
}

fn error_at(at: Option<TextPlace>, message: String) -> Noted {
    Noted { severity: Severity::Error, at, message }
}

/// Looks at the last node of `path`.
fn look(path: &[ASTNode<'_>], table: &Table, checked: &mut Checked) {
    let (expr, above) = match path.split_last() {
        Some((ASTNode::Expr(expr), above)) => (expr, above),
        Some((ASTNode::Stmt(stmt), _)) => return names(stmt, table, checked),
        _ => return,
    };
    match expr {
        Expr::FnCall(call, _) if call.name == "on_end" => checked.has_on_end = true,
        Expr::Dot(..) | Expr::Index(..) if !continues(expr, above.last()) => chain(expr, above.last(), table, checked),
        _ => {}
    }
}

/// Notes each name `stmt` makes or sets that is an area's or a device's: the app's name wins there, so the script's
/// value would be lost.
fn names(stmt: &Stmt, table: &Table, checked: &mut Checked) {
    let made = match stmt {
        Stmt::Var(parts, ..) => vec![(parts.0.name.as_str(), parts.0.pos)],
        Stmt::For(parts, _) => std::iter::once(&parts.0).chain(&parts.1).map(|name| (name.name.as_str(), name.pos)).collect(),
        Stmt::Assignment(parts) => variable(&parts.1.lhs),
        Stmt::TryCatch(parts, _) => variable(&parts.expr),
        _ => Vec::new(),
    };
    let made = made.into_iter().filter(|(name, _)| root(name, table).is_some());
    checked.findings.extend(made.map(|(name, at)| taken(name, place(at))));
}

/// The name of `expr`, when it is a variable and nothing more.
fn variable(expr: &Expr) -> Vec<(&str, Position)> {
    match expr {
        Expr::Variable(parts, _, at) => vec![(parts.1.as_str(), *at)],
        _ => Vec::new(),
    }
}

fn taken(name: &str, at: Option<TextPlace>) -> Noted {
    error_at(at, format!("`{name}` is a name of the app: give the variable another one"))
}

/// Whether `expr` is the rest of the chain that `above` starts.
fn continues(expr: &Expr, above: Option<&ASTNode<'_>>) -> bool {
    match above {
        Some(ASTNode::Expr(Expr::Dot(parent, ..))) => std::ptr::eq(expr, &raw const parent.rhs),
        Some(ASTNode::Expr(Expr::Index(parent, flags, _))) => !flags.contains(ASTFlags::BREAK) && std::ptr::eq(expr, &raw const parent.rhs),
        _ => false,
    }
}

/// The start of the chain `expr` and its links.
fn links(expr: &Expr) -> (&Expr, Vec<Link<'_>>) {
    let mut links = Vec::new();
    let start = match expr {
        Expr::Dot(first, ..) | Expr::Index(first, ..) => &first.lhs,
        other => return (other, links),
    };
    let mut rest = expr;
    loop {
        let (is_index, both, flags) = match rest {
            Expr::Dot(both, flags, _) => (false, both, flags),
            Expr::Index(both, flags, _) => (true, both, flags),
            _ => break,
        };
        // an index that ends its chain may be a chain of its own
        let has_more = matches!(both.rhs, Expr::Dot(..) | Expr::Index(..)) && !(is_index && flags.contains(ASTFlags::BREAK));
        let link = match &both.rhs {
            Expr::Dot(next, ..) | Expr::Index(next, ..) if has_more => &next.lhs,
            link => link,
        };
        links.push(match link {
            _ if is_index => Link::Index(if let Expr::IntegerConstant(index, _) = link {
                Some(*index)
            } else {
                None
            }),
            Expr::Property(name, at) => Link::Name(&name.2, *at),
            Expr::MethodCall(call, at) => Link::Call(&call.name, *at),
            // a chain holds nothing else after a dot
            _ => break,
        });
        if !has_more {
            break;
        }
        rest = &both.rhs;
    }
    (start, links)
}

/// Notes the command the chain `expr` names, and each call in it that is not named.
fn chain(expr: &Expr, above: Option<&ASTNode<'_>>, table: &Table, checked: &mut Checked) {
    let (start, links) = links(expr);
    let mut path = match start {
        Expr::Variable(name, ..) => root(&name.1, table),
        _ => None,
    };
    let is_written = matches!(above, Some(ASTNode::Stmt(Stmt::Assignment(both))) if std::ptr::eq(expr, &raw const both.1.lhs));
    let last = links.len().saturating_sub(1);
    for (index, link) in links.iter().enumerate() {
        let (name, at) = match link {
            Link::Index(index) => {
                let index = index.map_or(ANY_INDEX.to_owned(), |index| format!("[{index}]"));
                path = path.map(|path| path + index.as_str());
                continue;
            }
            Link::Name(name, at) | Link::Call(name, at) => (*name, *at),
        };
        let is_act = matches!(link, Link::Call(..)) || (is_written && index == last);
        let Some(base) = path.take() else {
            if is_act {
                unnamed(name, at, table, checked);
            }
            continue;
        };
        let here = format!("{base}.{name}");
        if let Some(command) = table.command(&here) {
            // an array is an area too: its elements follow
            let is_area = matches!(links.get(index + 1), Some(Link::Index(_)));
            if is_area {
                path = Some(here);
            } else if let Some(at) = place(at) {
                checked.calls.push(Named { at, path: Some(here), effects: command.effects });
            }
        } else if table.is_area(&here) {
            path = Some(here);
        } else {
            checked.findings.push(error_at(place(at), format!("`{here}` names no command")));
        }
    }
}

/// Notes a call or a write of `name` on something the text does not name, when a command that does more than read has
/// that name.
fn unnamed(name: &str, at: Position, table: &Table, checked: &mut Checked) {
    let is_risky = table.iter().any(|command| command.item.ident == name && !command.effects.is_read());
    if let Some(at) = place(at).filter(|_| is_risky) {
        checked.calls.push(Named { at, path: None, effects: Effects::DESTRUCTIVE });
    }
}
