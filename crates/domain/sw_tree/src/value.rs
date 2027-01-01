//! A device's values as text and back: Rust expressions, quantities with their units (`q!(500 ms)`), as
//! `ww_quantity::expr` writes and reads them; or Rust's debug form of the model's value.

use core::fmt;
use std::error::Error;
use ww_self::{ApiBundleOwned, ArgumentOwned, TypeOwned, ValueOwned};

/// How a value reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Style {
    /// A Rust expression, quantities with their units: `Mode::Fast`, `Some(q!(120 Ω))`.
    #[default]
    Rust,
    /// The model's value in Rust's debug form, every field named.
    Debug,
}

/// A value of an answer as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The value in its [Style].
    pub text: String,
    /// The call succeeded, and its result is the type's own `Err`.
    pub user_error: bool,
}

/// What failed on the way between bytes, a value and text.
#[derive(Debug)]
pub enum ValueError {
    /// The bytes are no value of the type.
    Decode(Box<dyn Error + Send + Sync>),
    /// The value has no bytes, or no default.
    Encode(Box<dyn Error + Send + Sync>),
    /// The text is no Rust expression of a value of the type, or the value has none.
    Text(String),
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "the answer is no value of its type: {error}"),
            Self::Encode(error) => write!(f, "the value cannot be sent: {error}"),
            Self::Text(why) => write!(f, "{why}"),
        }
    }
}

impl Error for ValueError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Decode(error) | Self::Encode(error) => Some(error.as_ref()),
            Self::Text(_) => None,
        }
    }
}

/// The `bytes` of an answer of type `ty` as text in `style`; `None` for a type of nothing: a write, a method that
/// returns nothing.
///
/// # Errors
///
/// [ValueError] when the bytes are no value of `ty`.
pub fn show(bytes: &[u8], ty: Option<&TypeOwned>, model: &ApiBundleOwned, style: Style) -> Result<Shown, ValueError> {
    let Some(ty) = ty else {
        return Ok(Shown { text: "done".to_owned(), user_error: false });
    };
    let value = ValueOwned::des_shrink_wrap_dyn(bytes, ty, model).map_err(|error| ValueError::Decode(error.into()))?;
    let text = match style {
        Style::Rust => text_of(&value, ty, model)?,
        Style::Debug => format!("{value:?}"),
    };
    Ok(Shown { text, user_error: matches!(value, ValueOwned::Result(Err(_))) })
}

/// The `bytes` a refused write answered as text in `style`, as a method's `Err` is shown; `error` is the error type
/// of the property, [write_error](wire_weaver::by_path::write_error) of its path.
///
/// # Errors
///
/// [ValueError] when the property has no error type or the bytes are no refusal of it.
pub fn refused(bytes: &[u8], error: Option<&TypeOwned>, model: &ApiBundleOwned, style: Style) -> Result<Shown, ValueError> {
    let error = error.ok_or_else(|| ValueError::Text("refused, for a reason the device's API does not name".to_owned()))?;
    let answered = TypeOwned::Result {
        ok_ty: Box::new(TypeOwned::Tuple(Vec::new())),
        err_ty: Box::new(error.clone()),
    };
    show(bytes, Some(&answered), model, style)
}

/// `bytes` in hex, as the answer's tooltip shows them: "[0A, 1B]".
pub fn hex(bytes: &[u8]) -> String {
    format!("{bytes:02X?}")
}

/// `value` of type `ty` as a Rust expression on one line.
///
/// # Errors
///
/// [ValueError::Text] for a value no literal writes: a value that does not match its type.
pub fn text_of(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<String, ValueError> {
    ww_quantity::expr::to_expr(value, ty, model).map_err(|error| ValueError::Text(format!("{error:#}")))
}

/// The text a person starts from for a value of type `ty`: its default.
///
/// # Errors
///
/// [ValueError] for a type without a default.
pub fn default_text(ty: &TypeOwned, model: &ApiBundleOwned) -> Result<String, ValueError> {
    let value = ValueOwned::default(ty, model).map_err(|error| ValueError::Encode(error.into()))?;
    text_of(&value, ty, model)
}

/// The Rust expression `text` as a value of type `ty`.
///
/// # Errors
///
/// [ValueError::Text] when the text is no Rust expression or no value of `ty`.
pub fn parse(text: &str, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<ValueOwned, ValueError> {
    ww_quantity::expr::parse_value(text, ty, model).map_err(|error| ValueError::Text(format!("{error:#}")))
}

/// The bytes of `value` of type `ty`, for a write; an item of a sink has those of [encode_item].
///
/// # Errors
///
/// [ValueError::Encode] when the value does not fit its type.
pub fn encode(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Vec<u8>, ValueError> {
    value.ser_shrink_wrap_dyn(ty, model).map_err(|error| ValueError::Encode(error.into()))
}

/// The bytes of `value`, an item of a sink of type `ty`: of a sink of bytes those bytes alone, of any other as [encode] has
/// them. What the device gets of a sink of bytes is the payload as it came, so a length behind it would be one more byte.
///
/// # Errors
///
/// [ValueError::Encode] when the value does not fit its type.
pub fn encode_item(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Vec<u8>, ValueError> {
    let mut encoded = encode(value, ty, model)?;
    let is_bytes = ty.is_byte_slice(model).map_err(|error| ValueError::Encode(error.into()))?;
    if let (true, ValueOwned::Vec(bytes) | ValueOwned::Array(bytes)) = (is_bytes, value) {
        // the bytes come first, their length stands behind them
        encoded.truncate(bytes.len());
    }
    Ok(encoded)
}

/// The bytes of the arguments `values` of a call to a method of `args`.
///
/// # Errors
///
/// [ValueError::Encode] when a value does not fit its argument.
pub(crate) fn encode_args(values: &[ValueOwned], args: &[ArgumentOwned], model: &ApiBundleOwned) -> Result<Vec<u8>, ValueError> {
    ValueOwned::ser_args_dyn(values, args, model).map_err(|error| ValueError::Encode(error.into()))
}
