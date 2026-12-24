//! A text in parts: its functions with their bodies, and its lines.

use rhai::{AST, ASTNode, Position, Stmt};

/// A function of a text, a closure among them.
pub struct Function {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
    /// Whether `body` holds the statements of several functions, so any of them may be the last one of its function.
    pub is_joined: bool,
    /// Where its body starts.
    pub at: Position,
}

/// The place of a function among those of its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionIndex(usize);

impl FunctionIndex {
    /// Each of `functions`, all those of a text, with its place.
    pub fn each(functions: &[Function]) -> impl Iterator<Item = (Self, &Function)> {
        functions.iter().enumerate().map(|(index, function)| (Self(index), function))
    }

    /// The place as a number, 0 the first.
    pub const fn get(self) -> usize {
        self.0
    }

    /// The scope of the function's variables: 0 is the text outside functions.
    pub const fn scope(self) -> usize {
        self.0 + 1
    }
}

/// The functions of `ast`, in the order of the text: the engine keeps them in one that changes from build to build.
///
/// The engine keeps the type of a body to itself, but it walks through one: a tree with only that function in it gives
/// its statements. The filter of `clone_functions_only_filtered` does nothing in Rhai 1.27, so `retain_functions` picks
/// the function. Two functions with one name and as many parameters, for two types of `this`, get both bodies.
pub fn functions(ast: &AST) -> Vec<Function> {
    let made = ast.iter_fn_def().map(|function| {
        let is_it = |name: &str, params: usize| name == function.name.as_str() && params == function.params.len();
        let mut body = Vec::new();
        let mut alone = ast.clone_functions_only();
        alone.retain_functions(|_, _, name, params| is_it(name, params));
        alone.walk(&mut |path| {
            if let [ASTNode::Stmt(statement)] = path {
                body.push((*statement).clone());
            }
            true
        });
        body.sort_by_key(Stmt::position);
        Function {
            is_joined: ast.iter_fn_def().filter(|other| is_it(&other.name, other.params.len())).count() > 1,
            name: function.name.to_string(),
            params: function.params.iter().map(ToString::to_string).collect(),
            body,
            at: function.body.start_position(),
        }
    });
    let mut made: Vec<_> = made.collect();
    made.sort_by(|one, other| (one.at, &one.name, &one.params).cmp(&(other.at, &other.name, &other.params)));
    made
}

/// The lines of a text.
pub struct Lines<'t>(Vec<&'t str>);

impl<'t> Lines<'t> {
    /// The lines of `text`.
    pub fn new(text: &'t str) -> Self {
        Self(text.split('\n').collect())
    }

    /// Whether a `(` stands from `from` to before `to`; also when one of them has no place.
    pub fn opens_between(&self, from: Position, to: Position) -> bool {
        let (Some(first), Some(last)) = (from.line(), to.line()) else {
            return true;
        };
        let (start, end) = (column(from), column(to));
        (first..=last).any(|number| {
            let line = number.checked_sub(1).and_then(|index| self.0.get(index)).copied().unwrap_or_default();
            let skipped = if number == first { start } else { 0 };
            let taken = if number == last { end } else { usize::MAX };
            line.chars().take(taken).skip(skipped).any(|letter| letter == '(')
        })
    }

    /// Whether the last letter before `at` on its line is a `)`; also when `at` has no place or starts its line.
    pub fn closes_before(&self, at: Position) -> bool {
        let line = at.line().and_then(|number| self.0.get(number.checked_sub(1)?));
        let before: Option<String> = line.map(|line| line.chars().take(column(at)).collect());
        before.is_none_or(|before| before.trim_end().is_empty() || before.trim_end().ends_with(')'))
    }
}

/// How many letters stand before `at` on its line.
fn column(at: Position) -> usize {
    at.position().map_or(0, |column| column.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::engine;
    use sw_script::Limits;

    #[test]
    fn each_function_has_its_own_statements() {
        let text = "fn one() { 1; } fn two(a) { 1; 2; } fn two(a, b) { 1; 2; 3; } let f = |x| { 1; 2; 3; 4; }; one();";
        let ast = engine(&Limits::default()).compile(text).expect("it is right");
        let mut sizes: Vec<_> = functions(&ast).iter().map(|function| function.body.len()).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 2, 3, 4], "none has the statements of another");
    }

    #[test]
    fn the_functions_stand_in_the_order_of_the_text() {
        let text: String = (0..40)
            .map(|number| format!("fn int.of{number}() {{ {number}; }} fn string.of{number}() {{ 1; }}\n"))
            .collect();
        let ast = engine(&Limits::default()).compile(text).expect("it is right");
        let made = functions(&ast);
        let names: Vec<_> = made.iter().map(|function| function.name.clone()).collect();
        let written: Vec<_> = (0..80).map(|index| format!("of{}", index / 2)).collect();
        assert_eq!(names, written);
        assert!(made.iter().all(|function| function.is_joined), "each name stands twice");
        let is_sorted = |function: &Function| function.body.is_sorted_by_key(Stmt::position);
        assert!(made.iter().all(is_sorted), "and so do the statements of both");
    }

    #[test]
    fn a_parenthesis_is_found_between_two_places() {
        let lines = Lines::new("a & (1 != 0);\nb & 1 != 0;");
        assert!(lines.opens_between(Position::new(1, 3), Position::new(1, 6)));
        assert!(!lines.opens_between(Position::new(2, 3), Position::new(2, 5)));
        assert!(lines.opens_between(Position::NONE, Position::new(2, 5)), "nothing is claimed without a place");
    }

    #[test]
    fn a_closed_parenthesis_is_found_before_a_place() {
        let lines = Lines::new("(0 == a) & 1;\n0 == a & 1;");
        assert!(lines.closes_before(Position::new(1, 10)));
        assert!(!lines.closes_before(Position::new(2, 8)));
    }
}
