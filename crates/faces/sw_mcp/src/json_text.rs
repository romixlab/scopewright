//! A JSON document a command takes or answers as text ([sw_capture_api]'s `JsonText`, AI-36): an agent writes and reads
//! the document itself, not a text with every quote escaped.

use crate::FaceError;
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use ww_self::{ApiBundleOwned, ArgumentOwned, TypeLocationOwned, TypeOwned};

/// The type's name, its crate and its one field.
const NAME: &str = "JsonText";
const CRATE: &str = "sw_capture_api";
const FIELD: &str = "json";

/// Whether `ty` is the type in `model`: a device's own type of that name is not.
fn is_text(model: &ApiBundleOwned, ty: &TypeOwned) -> bool {
    let TypeOwned::OutOfLine { type_idx } = ty else {
        return false;
    };
    model
        .get_ty(type_idx.0)
        .is_ok_and(|(held, at)| is_ours(held, model.crate_version(at).ok().map(|from| from.crate_id.as_str())))
}

/// Whether `held` of the crate `from` is it.
fn is_ours(held: &TypeOwned, from: Option<&str>) -> bool {
    matches!(held, TypeOwned::Struct(held) if held.ident == NAME) && from == Some(CRATE)
}

/// `args` as the codec takes them: each document among them as its text.
pub(crate) fn closed<'a>(model: &ApiBundleOwned, params: &[ArgumentOwned], args: &'a Value) -> Cow<'a, Value> {
    let mut args = Cow::Borrowed(args);
    for param in params.iter().filter(|param| is_text(model, &param.ty)) {
        let Some(document) = args.get(&param.ident).map(ToString::to_string) else {
            continue;
        };
        args.to_mut()[&param.ident] = json!({ FIELD: document });
    }
    args
}

/// `answer`, a value of type `ty`, with the document it holds in place of its text.
pub(crate) fn opened(model: &ApiBundleOwned, ty: &TypeOwned, mut answer: Value) -> Result<Value, FaceError> {
    if is_text(model, ty) {
        let text = answer[FIELD].as_str().unwrap_or_default();
        return serde_json::from_str(text).map_err(|error| FaceError::Model(error.into()));
    }
    if let TypeOwned::Result { ok_ty, .. } = ty
        && let Some(ok) = answer.get_mut("Ok")
    {
        *ok = opened(model, ok_ty, ok.take())?;
    }
    Ok(answer)
}

/// Says in `schema` that the document itself is taken and given.
pub(crate) fn describe(model: &ApiBundleOwned, schema: &mut Value) {
    let is_held = |location: &TypeLocationOwned| match location {
        TypeLocationOwned::InLine { ty, crate_idx } => {
            is_ours(ty, model.crate_version(crate_idx.0).ok().map(|from| from.crate_id.as_str()))
        }
        _ => false,
    };
    if !model.types.iter().any(is_held) {
        return;
    }
    if let Some(held) = schema.get_mut("$defs").and_then(|defs| defs.get_mut(NAME)) {
        let about = "A JSON object, written as it is.";
        *held = Value::Object(Map::from_iter([
            ("type".to_owned(), json!("object")),
            ("title".to_owned(), json!(NAME)),
            ("description".to_owned(), json!(about)),
        ]));
    }
}
