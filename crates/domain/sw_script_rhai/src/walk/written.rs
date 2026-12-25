//! A value as a text writes it, for the check of arguments.

use rhai::Expr;
use sw_script::check::args::Written;

/// What `expr` writes out.
pub fn written(expr: &Expr) -> Written {
    match expr {
        Expr::IntegerConstant(number, _) => Written::Number(number.to_string()),
        Expr::FloatConstant(number, _) => Written::Number(number.to_string()),
        Expr::Map(parts, _) => {
            let entries = parts.0.iter().map(|(key, value)| (key.name.to_string(), written(value)));
            Written::Map(entries.collect())
        }
        Expr::FnCall(call, _) => match (call.name.as_str(), call.args.as_slice()) {
            ("q", [Expr::StringConstant(text, _)]) => Written::Quantity(text.to_string()),
            ("-", [value]) => match written(value) {
                Written::Number(number) => Written::Number(format!("-{number}")),
                _ => Written::Other,
            },
            _ => Written::Other,
        },
        _ => Written::Other,
    }
}
