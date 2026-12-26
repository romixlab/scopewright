//! The items of a lane as a look sees them.

use eventfull_show_api::BatchItemOwned;
use eventfull_view::decode::{Cell, CellValue, Cells, ShownType};
use sw_script::{Value, items};

/// `items` of the type `of`, each as the value a look takes.
pub(crate) fn of_items(of: &ShownType, items: &[BatchItemOwned]) -> Vec<Value> {
    let mut cells = Cells::default();
    items.iter().map(|item| of_item(of, item, &mut cells)).collect()
}

/// `item` in the form the app has for its type, else its fields by name, as the event table has them.
fn of_item(of: &ShownType, item: &BatchItemOwned, cells: &mut Cells) -> Value {
    let ty = of.ty.as_ref();
    let own = ty.and_then(|ty| items::shown(&ty.krate.crate_id, &ty.path, &item.payload));
    own.unwrap_or_else(|| {
        of.plain.cells(&item.payload, item.flags, cells);
        Value::Map(cells.iter().map(field).collect())
    })
}

fn field(cell: Cell<'_>) -> (String, Value) {
    let value = match cell.value {
        CellValue::Int(value) => Value::Integer(value),
        CellValue::Number(value) => items::number(value, cell.unit),
        CellValue::Flag(flag) => Value::Flag(flag),
        // a long text is cut for a table, not for a script
        CellValue::Text(text) => Value::Text(cell.whole.unwrap_or(text).to_owned()),
    };
    (cell.name.to_owned(), value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::decode::Decoders;
    use sw_items::script::{FieldValueOwned, SCRIPT_ITEM_PATH, ScriptFieldOwned, ScriptItemOwned, Verdict};
    use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

    fn item(payload: Vec<u8>) -> BatchItemOwned {
        BatchItemOwned { flags: 0, payload }
    }

    #[test]
    fn a_decoded_item_has_its_values_by_name() {
        let decoded = ScriptItemOwned {
            title: MaxLen::new("GGA".to_owned()).expect("short"),
            verdict: Verdict::Bad,
            values: MaxLen::new(vec![ScriptFieldOwned {
                name: MaxLen::new("fix".to_owned()).expect("short"),
                value: FieldValueOwned::Flag(true),
            }])
            .expect("one"),
            bytes: MaxLen::new(vec![1, 2]).expect("two"),
        };
        let of = ShownType {
            ty: Some(sw_items::type_ref_owned(SCRIPT_ITEM_PATH)),
            bundle: None,
            plain: Decoders::default().for_type(None),
        };
        let values = of_items(&of, &[item(decoded.to_ww_bytes_owned().expect("it encodes"))]);
        let fields = [
            ("title", Value::Text("GGA".to_owned())),
            ("ok", Value::Flag(false)),
            ("bytes", Value::Bytes(vec![1, 2])),
            ("fix", Value::Flag(true)),
        ];
        let fields = fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        assert_eq!(values, [Value::Map(fields)]);
    }

    #[test]
    fn an_item_of_an_unknown_type_has_its_plain_text() {
        let of = ShownType {
            ty: None,
            bundle: None,
            plain: Decoders::default().for_type(None),
        };
        let values = of_items(&of, &[item(b"hello".to_vec())]);
        let [Value::Map(fields)] = values.as_slice() else {
            panic!("{values:?}")
        };
        let [(name, Value::Text(text))] = fields.as_slice() else {
            panic!("{fields:?}")
        };
        assert_eq!(name, "label");
        assert!(text.contains("hello"), "{text}");
    }
}
