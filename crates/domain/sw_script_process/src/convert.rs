//! Values of a script as the messages carry them, and back.

use core::fmt;
use std::vec::IntoIter;
use sw_api_types::SessionTime;
use sw_link::script::{End, FlatOwned, NODES_MAX, NodeOwned, NumberOwned, ScaleOwned, Stored, UnitOwned};
use sw_script::Value;
use sw_script::value::DEPTH_MAX;
use ww_api::prelude::*;
use ww_quantity::{DynPrefix, DynQuantity, DynUnit, NumBounds, Storage};
use ww_self::units::Bound;
use ww_si::units::Item;
use ww_si::{Count, Nanos, SIExpr};

/// Levels of the values of one message: what lies below [DEPTH_MAX] was cut to [Value::Unit], one level more.
const LEVELS_MAX: usize = DEPTH_MAX + 1;

/// A value has more than [NODES_MAX] values in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a value holds at most {NODES_MAX} values")
    }
}

impl core::error::Error for TooLarge {}

/// The other side sent what makes no sense, and this is what is wrong with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Garbled(pub &'static str);

impl fmt::Display for Garbled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl core::error::Error for Garbled {}

/// `value` for a message.
///
/// # Errors
///
/// [TooLarge].
pub fn flat(value: &Value) -> Result<FlatOwned, TooLarge> {
    let mut nodes = Vec::new();
    add(&mut nodes, value, DEPTH_MAX)?;
    FlatOwned::holding(nodes)
}

/// The list of `values` for a message.
///
/// # Errors
///
/// [TooLarge].
pub(crate) fn flat_list(values: &[Value]) -> Result<FlatOwned, TooLarge> {
    let mut nodes = vec![NodeOwned::List { count: count(values.len())? }];
    values.iter().try_for_each(|value| add(&mut nodes, value, DEPTH_MAX))?;
    FlatOwned::holding(nodes)
}

/// The map of `values` by name for a message.
///
/// # Errors
///
/// [TooLarge].
pub fn flat_map(values: &[(String, Value)]) -> Result<FlatOwned, TooLarge> {
    let mut nodes = vec![NodeOwned::Map { count: count(values.len())? }];
    for (name, value) in values {
        nodes.push(NodeOwned::Text(name.clone()));
        add(&mut nodes, value, DEPTH_MAX)?;
    }
    FlatOwned::holding(nodes)
}

/// Makes a [FlatOwned] of its nodes.
trait Holding: Sized {
    fn holding(nodes: Vec<NodeOwned>) -> Result<Self, TooLarge>;
}

impl Holding for FlatOwned {
    fn holding(nodes: Vec<NodeOwned>) -> Result<Self, TooLarge> {
        Ok(Self { nodes: MaxLen::new(nodes).or(Err(TooLarge))? })
    }
}

fn count(len: usize) -> Result<Count<Item, u32>, TooLarge> {
    u32::try_from(len).map(Count::new).or(Err(TooLarge))
}

/// Adds `value` to `nodes`; one with more than `left` levels is cut to [Value::Unit] below them.
fn add(nodes: &mut Vec<NodeOwned>, value: &Value, left: usize) -> Result<(), TooLarge> {
    if nodes.len() >= NODES_MAX {
        return Err(TooLarge);
    }
    let Some(below) = left.checked_sub(1) else {
        nodes.push(NodeOwned::Unit);
        return Ok(());
    };
    if let Some(numbers) = floats(value) {
        nodes.push(NodeOwned::Floats(MaxLen::new(numbers).or(Err(TooLarge))?));
        return Ok(());
    }
    nodes.push(node(value)?);
    match value {
        Value::List(values) => values.iter().try_for_each(|value| add(nodes, value, below)),
        Value::Map(fields) => fields.iter().try_for_each(|(name, value)| {
            nodes.push(NodeOwned::Text(name.clone()));
            add(nodes, value, below)
        }),
        _ => Ok(()),
    }
}

/// The numbers of `value` when it is a list of floats and nothing else, not an empty one.
fn floats(value: &Value) -> Option<Vec<f64>> {
    let Value::List(values) = value else { return None };
    // most other lists end at the first
    let is_float = |value: &Value| matches!(value, Value::Float(_));
    if !values.first().is_some_and(is_float) {
        return None;
    }
    let number = |value: &Value| if let Value::Float(number) = value { Some(*number) } else { None };
    values.iter().map(number).collect()
}

/// The node `value` begins with; what a list or a map holds follows it.
// spirit-level: allow(function-complexity) one node per kind of value, a split would scatter them
fn node(value: &Value) -> Result<NodeOwned, TooLarge> {
    Ok(match value {
        Value::Unit => NodeOwned::Unit,
        Value::Flag(flag) => NodeOwned::Flag(*flag),
        Value::Integer(value) => NodeOwned::Integer(*value),
        Value::Float(value) => NodeOwned::Float(*value),
        Value::Text(text) => NodeOwned::Text(text.clone()),
        Value::Bytes(bytes) => NodeOwned::Bytes(bytes.clone()),
        Value::Quantity(quantity) => NodeOwned::Quantity(Box::new(number(quantity))),
        Value::Time(at) => NodeOwned::Time(Nanos::new(at.raw())),
        Value::List(values) => NodeOwned::List { count: count(values.len())? },
        Value::Map(fields) => NodeOwned::Map { count: count(fields.len())? },
    })
}

/// The value of a message.
///
/// # Errors
///
/// [Garbled] when the nodes are not exactly those of one value, or lie too deep.
pub fn value(flat: FlatOwned) -> Result<Value, Garbled> {
    let mut nodes = flat.nodes.into_inner().into_iter();
    // a list or a map of arguments holds values of all levels
    let value = read(&mut nodes, LEVELS_MAX + 1)?;
    if nodes.next().is_some() {
        return Err(Garbled("a value is followed by more than it holds"));
    }
    Ok(value)
}

// spirit-level: allow(function-complexity) one value per kind of node, a split would scatter them
fn read(nodes: &mut IntoIter<NodeOwned>, left: usize) -> Result<Value, Garbled> {
    let below = left.checked_sub(1).ok_or(Garbled("a value is nested too deep"))?;
    Ok(match nodes.next().ok_or(Garbled("a value ends before all it holds"))? {
        NodeOwned::Unit => Value::Unit,
        NodeOwned::Flag(flag) => Value::Flag(flag),
        NodeOwned::Integer(value) => Value::Integer(value),
        NodeOwned::Float(value) => Value::Float(value),
        NodeOwned::Text(text) => Value::Text(text),
        NodeOwned::Bytes(bytes) => Value::Bytes(bytes),
        NodeOwned::Quantity(number) => Value::quantity(quantity(*number)?),
        NodeOwned::Time(at) => Value::Time(SessionTime::new(at)),
        NodeOwned::List { count } => Value::List((0..count.get()).map(|_| read(nodes, below)).collect::<Result<_, _>>()?),
        NodeOwned::Map { count } => Value::Map((0..count.get()).map(|_| entry(nodes, below)).collect::<Result<_, _>>()?),
        NodeOwned::Floats(numbers) => Value::List(numbers.into_inner().into_iter().map(Value::Float).collect()),
        NodeOwned::Unknown(_) => return Err(Garbled("a value is of an unknown kind")),
    })
}

/// A name of a map, and its value.
fn entry(nodes: &mut IntoIter<NodeOwned>, left: usize) -> Result<(String, Value), Garbled> {
    match nodes.next() {
        Some(NodeOwned::Text(name)) => Ok((name, read(nodes, left)?)),
        _ => Err(Garbled("a value in a map has no name")),
    }
}

fn number(quantity: &DynQuantity) -> NumberOwned {
    let scale = match &quantity.prefix {
        DynPrefix::Si(prefix) => ScaleOwned::Prefix(*prefix),
        DynPrefix::Exact { symbol, magnitude } => ScaleOwned::Exact { symbol: symbol.clone(), magnitude: **magnitude },
    };
    let unit = quantity.unit.to_si_expr();
    NumberOwned {
        scale,
        value: quantity.value,
        unit: unit.map_or_else(|| UnitOwned::Named(quantity.unit.name()), UnitOwned::Known),
        storage: quantity.storage.as_ref().map(|storage| Stored {
            base: storage.base.clone(),
            min: storage.bounds.min.map(end),
            max: storage.bounds.max.map(end),
            is_nan_allowed: storage.bounds.nan,
            is_finite: storage.bounds.finite,
        }),
        origin: quantity.origin.clone(),
    }
}

fn end(bound: Bound) -> End {
    match bound {
        Bound::Int(value) => End::Integer(value),
        Bound::Float(value) => End::Float(value),
    }
}

fn quantity(number: NumberOwned) -> Result<DynQuantity, Garbled> {
    const NO_UNIT: Garbled = Garbled("the unit of a number is garbled");
    let prefix = match number.scale {
        ScaleOwned::Prefix(prefix) => DynPrefix::Si(prefix),
        ScaleOwned::Exact { symbol, magnitude } => DynPrefix::new(&symbol, magnitude),
        ScaleOwned::Unknown(_) => return Err(Garbled("the scale of a number is garbled")),
    };
    let unit = match number.unit {
        UnitOwned::Known(expr) => {
            let bytes = expr.to_ww_bytes_owned().or(Err(NO_UNIT))?;
            let expr = SIExpr::from_ww_bytes(&bytes).or(Err(NO_UNIT))?;
            DynUnit::from_si_expr(&expr, &ww_si::units::TABLE)
        }
        UnitOwned::Named(name) => DynUnit::Unknown { name, docs: Vec::new() },
        UnitOwned::Unknown(_) => return Err(NO_UNIT),
    };
    let storage = number.storage.map(|stored| {
        let bounds = NumBounds {
            min: stored.min.map(bound).transpose()?,
            max: stored.max.map(bound).transpose()?,
            nan: stored.is_nan_allowed,
            finite: stored.is_finite,
        };
        Ok(Storage { base: stored.base, bounds })
    });
    Ok(DynQuantity {
        prefix,
        value: number.value,
        unit,
        storage: storage.transpose()?,
        origin: number.origin,
    })
}

fn bound(end: End) -> Result<Bound, Garbled> {
    match end {
        End::Integer(value) => Ok(Bound::Int(value)),
        End::Float(value) => Ok(Bound::Float(value)),
        End::Unknown(_) => Err(Garbled("the bounds of a number are garbled")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_quantity::parse_quantity;

    fn nodes(nodes: Vec<NodeOwned>) -> Result<Value, Garbled> {
        value(FlatOwned::holding(nodes).expect("they are few"))
    }

    #[test]
    fn a_value_survives_the_way_there_and_back() {
        let quantity = |text: &str| Value::quantity(parse_quantity(text, None).expect("a quantity"));
        let odd = DynQuantity {
            unit: DynUnit::Unknown { name: "Furlong".to_owned(), docs: Vec::new() },
            ..parse_quantity("3 V", None).expect("a quantity")
        };
        let list = Value::List(vec![
            Value::Unit,
            Value::Flag(true),
            Value::Integer(-5),
            Value::Float(1.5),
            Value::Bytes(vec![1, 2]),
            Value::Time(SessionTime::new(Nanos::new(7))),
            quantity("3.3 V"),
            quantity("5 m/s"),
            quantity("298 K"),
            Value::quantity(odd),
            Value::Map(Vec::new()),
            Value::List(Vec::new()),
            Value::List(vec![Value::Float(0.5), Value::Float(-2.0)]),
            Value::List(vec![Value::Float(0.5), Value::Integer(2)]),
        ]);
        let whole = Value::Map(vec![("a".to_owned(), list), (String::new(), Value::Text("ä".to_owned()))]);
        let sent = flat(&whole).expect("it is small").to_ww_bytes_owned().expect("it is written");
        let read = FlatOwned::from_ww_bytes_owned(&sent).expect("it is read");
        assert_eq!(value(read), Ok(whole));
    }

    #[test]
    fn what_lies_too_deep_is_cut_on_the_way_out_and_refused_on_the_way_in() {
        let mut deep = Value::Integer(1);
        for _ in 0..100 {
            deep = Value::List(vec![deep]);
        }
        let mut read = value(flat(&deep).expect("it is small")).expect("it was cut");
        let mut depth = 0;
        while let Value::List(mut inner) = read {
            read = inner.pop().expect("one value");
            depth += 1;
        }
        assert_eq!((depth, read), (DEPTH_MAX, Value::Unit));
        assert!(
            nodes(vec![NodeOwned::List { count: Count::new(1) }; 100]).is_err(),
            "nothing recurses deeper than its limit"
        );
    }

    #[test]
    fn nodes_that_are_no_value_are_refused() {
        for wrong in [
            vec![],
            vec![NodeOwned::Unit, NodeOwned::Unit],
            vec![NodeOwned::List { count: Count::new(u32::MAX) }, NodeOwned::Unit],
            vec![NodeOwned::Map { count: Count::new(1) }, NodeOwned::Unit, NodeOwned::Unit],
            vec![NodeOwned::Map { count: Count::new(1) }, NodeOwned::Text("a".to_owned())],
        ] {
            nodes(wrong).expect_err("it is no value");
        }
    }
}
