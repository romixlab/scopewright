//! The rows of `items` and `search`: samples as columns, anything else with a time each.

use crate::table::{Row, Spacing, Table};
use crate::{Asking, Refusal};
use eventfull_query::{Answer, FieldValue, ItemsAnswer};
use serde_json::{Map, Value, json};

/// What a row says only where it is not nought or false.
const TOLD_IF_SET: [&str; 5] = ["fields_left", "flags", "suspect", "open_start", "open_end"];

/// `answer` in its shape, with the `fields` asked for; as it is where it has no rows of a track.
pub(crate) fn shaped(asking: &Asking<'_>, answer: &Answer, fields: Option<&[String]>) -> Result<Value, Refusal> {
    let mut told = serde_json::to_value(answer)?;
    match answer {
        Answer::Items(items) => match samples(asking, items) {
            Some(mut table) => {
                table.pick(fields)?;
                let unit = items.items.rows.first().and_then(|row| row.fields.first()).map(|field| field.unit.as_str());
                let mut rows = table.told(0..table.rows.len());
                rows.insert("left".to_owned(), json!(items.items.left));
                rows.insert("next".to_owned(), json!(items.items.next));
                told["unit"] = json!(unit);
                told["items"] = Value::Object(rows);
            }
            None => timed(&mut told["items"]["rows"], fields)?,
        },
        Answer::Search(_) => timed(&mut told["found"]["rows"], fields)?,
        _ => {}
    }
    Ok(told)
}

/// The rows of `items` as a table where they are samples; a page without rows has none.
fn samples(asking: &Asking<'_>, items: &ItemsAnswer) -> Option<Table> {
    let first = items.items.rows.first()?;
    let step = asking.step(&items.track, &first.run)?;
    let columns: Vec<String> = first.fields.iter().map(|field| field.name.clone()).collect();
    let value = |value: &FieldValue| match value {
        FieldValue::Int(whole) => json!(whole),
        FieldValue::Number(number) => json!(number),
        FieldValue::Flag(flag) => json!(flag),
        FieldValue::Text(text) => json!(text),
    };
    let rows = items.items.rows.iter().map(|row| Row {
        at: row.at.start,
        text: row.at.text.clone(),
        run: row.run.clone(),
        number: row.number,
        cells: row.fields.iter().map(|field| value(&field.value)).collect(),
    });
    Some(Table {
        columns,
        rows: rows.collect(),
        spacing: Spacing::Time(Some(step)),
    })
}

/// Gives each of `rows` its time once, in ticks: `at`, and `end` where it lasts. Only the `fields` asked for stay.
fn timed(rows: &mut Value, fields: Option<&[String]>) -> Result<(), Refusal> {
    let Value::Array(rows) = rows else { return Ok(()) };
    if let Some(fields) = fields {
        known(rows, fields)?;
    }
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        *row = core::mem::take(row).into_iter().flat_map(|(name, value)| slim(name, value, fields)).collect();
    }
    Ok(())
}

/// What stays of the part `name` of a row.
fn slim(name: String, value: Value, fields: Option<&[String]>) -> Map<String, Value> {
    let mut stays = Map::new();
    match value {
        Value::Object(mut span) if name == "at" => {
            let (start, end) = (span.remove("start"), span.remove("end"));
            let is_lasting = end != start && end.as_ref().is_some_and(|end| !end.is_null());
            // a time the clock has no tick for is told in words
            let start = start.filter(|start| !start.is_null()).or_else(|| span.remove("text"));
            stays.insert(name, json!(start));
            if is_lasting {
                stays.insert("end".to_owned(), json!(end));
            }
        }
        Value::Array(mut held) if name == "fields" => {
            if let Some(fields) = fields {
                held.retain(|field| fields.iter().any(|name| field["name"] == name.as_str()));
            }
            stays.insert(name, Value::Array(held));
        }
        value => {
            let is_unset = value == json!(0) || value == json!(false);
            if !(is_unset && TOLD_IF_SET.contains(&name.as_str())) {
                stays.insert(name, value);
            }
        }
    }
    stays
}

/// Refuses a name of `fields` that none of `rows` has.
fn known(rows: &[Value], fields: &[String]) -> Result<(), Refusal> {
    let mut names: Vec<&str> = Vec::new();
    for field in rows.iter().filter_map(|row| row["fields"].as_array()).flatten() {
        if let Some(name) = field["name"].as_str().filter(|name| !names.contains(name)) {
            names.push(name);
        }
    }
    match fields.iter().find(|field| !names.contains(&field.as_str())) {
        Some(field) if !names.is_empty() => {
            let why = format!("no row here has \"{field}\"; there is {}", names.join(", "));
            Err(Refusal::argument("fields", why))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::timed;
    use serde_json::json;

    #[test]
    fn a_row_has_its_time_once_and_what_is_set() {
        let fields = json!([{ "name": "peak", "value": 0.5, "unit": "" }, { "name": "rise", "value": 1, "unit": "s" }]);
        let row = |end: i64, flags: u32| {
            json!({
                "number": 3, "at": { "start": 10, "end": end, "text": "10 ns", "length": "" }, "run": "a",
                "fields": fields, "fields_left": 0, "flags": flags, "suspect": false
            })
        };
        let mut rows = json!([row(10, 0), row(25, 2)]);
        timed(&mut rows, Some(&["peak".to_owned()])).expect("a field");
        let peak = json!([{ "name": "peak", "value": 0.5, "unit": "" }]);
        assert_eq!(rows[0], json!({ "number": 3, "at": 10, "run": "a", "fields": peak }));
        assert_eq!(rows[1], json!({ "number": 3, "at": 10, "end": 25, "run": "a", "fields": peak, "flags": 2 }));
        let refused = timed(&mut json!([row(10, 0)]), Some(&["rms".to_owned()])).expect_err("no such field");
        assert!(refused.to_string().contains("peak, rise"), "{refused}");
    }
}
