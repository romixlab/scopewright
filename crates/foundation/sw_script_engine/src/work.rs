//! The work a text costs before it runs, bounded: a stop reaches neither the check of a text nor its compiler.
//!
//! The compiler writes out each constant and compares it with every one it holds, so a text of many different constants
//! costs their number squared; so do the names of properties, of which it holds three each. A walk goes through a body of `switch` once for each value that leads to it.

use rhai::{AST, ASTNode, Expr, Position, Stmt};
use std::collections::BTreeMap;
use std::fmt::Debug;
use ww_si::Count;
use ww_si::units::Byte;

/// Most bytes the compiler compares for one text, each constant and each step of a walk counted as [EACH] more. That is a
/// fraction of a second of an optimized build.
const WORK_MAX: Count<Byte, u64> = Count::new(250_000_000);
/// What a constant costs beside its bytes, and a step of a walk, as bytes.
const EACH: u64 = 64;
/// What the names of one property cost to compare with those of another, as bytes: each of its three with each of three.
const PROPERTY: u64 = 90;

/// What the compiler holds: the constants, by how it writes them, each with the bytes up to its own end, and the names of
/// properties, each with its number.
#[derive(Default)]
struct Held {
    ends: BTreeMap<String, u64>,
    held: u64,
    properties: BTreeMap<String, u64>,
}

impl Held {
    /// Adds `value`, and gives the bytes the compiler compares to find it or to tell that it is new.
    fn add(&mut self, value: &dyn Debug) -> u64 {
        let text = format!("{value:?}");
        if let Some(end) = self.ends.get(&text) {
            return *end;
        }
        let compared = self.held;
        self.held = compared.saturating_add(EACH).saturating_add(text.len() as u64);
        self.ends.insert(text, self.held);
        compared
    }

    /// Adds the property `name`, and gives the cost of comparing its names.
    fn property(&mut self, name: &str) -> u64 {
        if let Some(number) = self.properties.get(name) {
            return number.saturating_mul(PROPERTY);
        }
        let number = self.properties.len() as u64;
        self.properties.insert(name.to_owned(), number);
        number.saturating_mul(PROPERTY)
    }

    /// Adds the constants and names `node` itself holds, and gives the bytes compared for them.
    fn of(&mut self, node: &ASTNode<'_>) -> u64 {
        match node {
            ASTNode::Expr(Expr::IntegerConstant(value, _)) => self.add(value),
            ASTNode::Expr(Expr::FloatConstant(value, _)) => self.add(&**value),
            ASTNode::Expr(Expr::CharConstant(value, _)) => self.add(value),
            ASTNode::Expr(Expr::StringConstant(value, _)) => self.add(value),
            ASTNode::Expr(Expr::DynamicConstant(value, _)) => self.add(value),
            ASTNode::Expr(Expr::Property(names, _)) => self.property(&names.2),
            ASTNode::Expr(Expr::Map(map, _)) => {
                let (computed, template) = &**map;
                let keys = computed.iter().map(|(key, _)| self.add(&key.name)).fold(0, u64::saturating_add);
                keys.saturating_add(self.add(template))
            }
            ASTNode::Stmt(Stmt::Switch(switch, _)) => {
                let cases = switch.1.cases.values();
                cases.map(|case| self.add(&case.value)).fold(0, u64::saturating_add)
            }
            _ => 0,
        }
    }
}

/// Whether `ast` costs at most [WORK_MAX].
///
/// # Errors
///
/// Where the text goes past it.
pub fn is_bounded(ast: &AST) -> Result<(), Position> {
    let (mut held, mut work, mut past) = (Held::default(), 0_u64, None);
    ast.walk(&mut |path| {
        let Some(node) = path.last() else { return true };
        work = work.saturating_add(EACH).saturating_add(held.of(node));
        if work > WORK_MAX.get() {
            past = Some(node.position());
        }
        past.is_none()
    });
    past.map_or(Ok(()), Err)
}
