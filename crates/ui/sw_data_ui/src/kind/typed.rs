//! Inputs as text: numbers with a unit, lists of them, names.

use egui::{Id, Response, TextEdit, Ui, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sw_chart_tables::Takes;
use ve_theme::props::parse_number;

/// The largest whole number that a float holds exactly.
const WHOLE_MAX: f64 = 9_007_199_254_740_992.0;

/// `value` as it is typed.
pub(super) fn written(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(list) if list.iter().all(|entry| entry.is_number() || entry.is_string()) => {
            list.iter().map(written).collect::<Vec<_>>().join("; ")
        }
        other => other.to_string(),
    }
}

/// What `text` gives for an input that takes `takes`; `None` for no text. One that is no number stays a text: it may have
/// a unit, and where it is wrong the chart says why.
pub(super) fn given(text: &str, takes: &Takes) -> Option<Value> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.starts_with(['{', '['])
        && let Ok(value) = serde_json::from_str(text)
    {
        return Some(value);
    }
    let list = |of: fn(&str) -> Value| Value::Array(text.split(';').map(str::trim).filter(|part| !part.is_empty()).map(of).collect());
    Some(match takes {
        Takes::Number | Takes::Whole => number(text),
        Takes::Numbers(_) => list(number),
        Takes::List(of) if matches!(**of, Takes::Number | Takes::Whole) => list(number),
        Takes::List(of) if matches!(**of, Takes::Text | Takes::Choice(_)) => list(|part| json!(part)),
        _ => json!(text),
    })
}

fn number(text: &str) -> Value {
    match parse_number(text) {
        // a count is written without a point
        Some(value) if value.fract() == 0.0 && value.abs() < WHOLE_MAX => json!(value as i64),
        Some(value) => json!(value),
        None => json!(text),
    }
}

/// A field of text for `value`, called `name`, that says `empty` while nothing is given. The value changes once the field
/// is left or Enter is pressed, not with every key.
pub(super) fn field(ui: &mut Ui, id: Id, (name, empty): (&str, &str), (value, takes): (&mut Option<Value>, &Takes)) -> Response {
    let being_typed = ui.data(|data| data.get_temp::<String>(id));
    let mut text = being_typed.unwrap_or_else(|| value.as_ref().map(written).unwrap_or_default());
    let edit = TextEdit::singleline(&mut text).id(id.with("text")).hint_text(empty).desired_width(f32::INFINITY);
    let response = ui.add(edit);
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(WidgetType::TextEdit, response.enabled(), name);
        info.current_text_value = Some(text.clone());
        info
    });
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
        // a text that says the same leaves the value as it was written
        if response.lost_focus() && value.as_ref().map(written).unwrap_or_default() != text {
            *value = given(&text, takes);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_units_and_lists_are_read_as_they_are_typed() {
        assert_eq!(given("  ", &Takes::Number), None);
        assert_eq!(given("0,5", &Takes::Number), Some(json!(0.5)));
        assert_eq!(given("3", &Takes::Whole), Some(json!(3)));
        assert_eq!(given("50 mV/s", &Takes::Number), Some(json!("50 mV/s")));
        assert_eq!(given("1; 2.5", &Takes::Numbers(2)), Some(json!([1, 2.5])));
        assert_eq!(given("a; b", &Takes::List(Box::new(Takes::Text))), Some(json!(["a", "b"])));
        let choices = Takes::List(Box::new(Takes::Choice(Vec::new())));
        assert_eq!(given("magnitude; phase", &choices), Some(json!(["magnitude", "phase"])));
        assert_eq!(given("5", &Takes::Text), Some(json!("5")));
        assert_eq!(given(r#"{"a": 1}"#, &Takes::Other), Some(json!({ "a": 1 })));
    }

    #[test]
    fn what_was_read_is_written_the_same() {
        for (text, takes) in [("1; 2.5", Takes::Numbers(2)), ("50 mV/s", Takes::Number), ("-3", Takes::Number)] {
            assert_eq!(written(&given(text, &takes).expect("given")), text);
        }
    }
}
