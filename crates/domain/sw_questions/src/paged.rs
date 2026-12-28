//! An answer whose rows are all read at once and given a page at a time.

use crate::Refusal;
use crate::room::Room;
use crate::table::Table;
use core::ops::Range;
use serde_json::{Map, Value, json};

/// An answer with a table.
pub(crate) struct Paged {
    /// What it says beside the rows.
    pub(crate) head: Map<String, Value>,
    /// The name the table has in it.
    pub(crate) under: &'static str,
    pub(crate) table: Table,
}

impl Paged {
    /// The rows from `first` on, as many as `room` takes, with the cursor of the next one.
    pub(crate) fn fitting(&self, first: usize, room: &Room) -> Result<String, Refusal> {
        let len = self.table.rows.len();
        if first > 0 && first >= len {
            return Err(Refusal::argument("cursor", "not one of an answer to this question"));
        }
        let mut end = len;
        loop {
            match room.takes(self.page(first..end)) {
                Ok(text) => return Ok(text),
                Err(over) => end = first + over.fewer(end - first)?,
            }
        }
    }

    fn page(&self, shown: Range<usize>) -> Value {
        let end = shown.end;
        let mut table = self.table.told(shown);
        let next = (end < self.table.rows.len()).then(|| end.to_string());
        table.insert("next".to_owned(), json!(next));
        let mut answer = self.head.clone();
        answer.insert(self.under.to_owned(), Value::Object(table));
        Value::Object(answer)
    }
}

/// The row that the `cursor` in `args` names, taken out of them.
pub(crate) fn cursor(args: &mut Map<String, Value>) -> Result<usize, Refusal> {
    match args.remove("cursor") {
        None | Some(Value::Null) => Ok(0),
        Some(cursor) => {
            let row = cursor.as_str().and_then(|cursor| cursor.parse().ok());
            row.ok_or_else(|| Refusal::argument("cursor", "not one of an answer"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Paged;
    use crate::room::Room;
    use crate::table::{Row, Spacing, Table};
    use serde_json::{Map, Value, json};

    #[test]
    fn the_cursor_leads_through_all_rows() {
        let row = |nth: i64| Row { at: Some(nth * 5), cells: vec![json!(nth)], ..Row::default() };
        let table = Table {
            columns: vec!["value".to_owned()],
            rows: (0..500).map(row).collect(),
            spacing: Spacing::Time(None),
        };
        let paged = Paged { head: Map::new(), under: "steps", table };
        let room = Room::of(&mut Map::from_iter([("bytes".to_owned(), json!(600))]), 60_000).expect("a limit");
        let (mut seen, mut first) = (Vec::new(), 0);
        loop {
            let text = paged.fitting(first, &room).expect("it fits");
            assert!(text.len() <= 600, "{} bytes", text.len());
            let page: Value = serde_json::from_str(&text).expect("JSON");
            let stretch = &page["steps"]["stretches"][0];
            assert_eq!(stretch["start"], json!(first * 5), "the page starts at its first row");
            seen.extend(stretch["rows"].as_array().expect("rows").iter().map(|row| row[0].as_i64()));
            let Some(next) = page["steps"]["next"].as_str() else { break };
            first = next.parse().expect("a row");
        }
        assert_eq!(seen, (0..500).map(Some).collect::<Vec<_>>());
        assert!(paged.fitting(500, &room).is_err(), "no cursor of an answer");
    }
}
