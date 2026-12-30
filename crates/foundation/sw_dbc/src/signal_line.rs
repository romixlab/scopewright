//! The line of a signal: `SG_ EngineSpeed : 24|16@1+ (0.125,0) [0|8031.875] "rpm" Dash`.

use crate::bits::{ByteOrder, Layout, SignalBits};
use crate::model::{Limits, Multiplex, NumberKind, Selection, Signal};
use crate::problem::Fault;
use crate::read::name_of;
use crate::token::{Kind, Tokens};
use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use sw_items::can::CAN_UNIT_MAX;
use ww_si::Index;

/// The signal after the word `SG_`.
pub(crate) fn read(tokens: &mut Tokens<'_>) -> Result<Signal, Fault> {
    let name = name_of(tokens.word("the name of a signal")?);
    let multiplex = multiplex(tokens)?;
    tokens.mark(':', "a colon")?;
    let (layout, number) = layout(tokens)?;
    let (factor, offset) = scale(tokens)?;
    let limits = limits(tokens)?;
    let unit = tokens.text()?.trim();
    Ok(Signal {
        name,
        layout,
        number,
        factor,
        offset,
        limits,
        unit: unit.get(..unit.floor_char_boundary(CAN_UNIT_MAX)).unwrap_or_default().to_owned(),
        multiplex,
        labels: Vec::new(),
        comment: String::new(),
    })
}

/// `(0.125,0)`: the factor and the offset.
fn scale(tokens: &mut Tokens<'_>) -> Result<(f64, f64), Fault> {
    tokens.mark('(', "the factor and offset in brackets")?;
    let factor = finite(tokens, "a factor")?;
    tokens.mark(',', "a comma")?;
    let offset = finite(tokens, "an offset")?;
    tokens.mark(')', "a closing bracket")?;
    Ok((factor, offset))
}

/// A number that is neither endless nor none.
fn finite(tokens: &mut Tokens<'_>, what: &'static str) -> Result<f64, Fault> {
    let number: f64 = tokens.number(what)?;
    if number.is_finite() {
        Ok(number)
    } else {
        Err(Fault::Expected(what))
    }
}

/// `M` for a selector, `m3` for a signal the value 3 picks, `m3M` for both; nothing for a plain signal.
fn multiplex(tokens: &mut Tokens<'_>) -> Result<Multiplex, Fault> {
    const WHAT: &str = "M, or m and a number";
    let Some(Kind::Word(word)) = tokens.peek().map(|token| token.kind) else {
        return Ok(Multiplex::default());
    };
    tokens.word(WHAT)?;
    let (picked, is_selector) = word.strip_suffix('M').map_or((word, false), |picked| (picked, true));
    if picked.is_empty() {
        return Ok(Multiplex { is_selector, by: None });
    }
    let value: u64 = picked.strip_prefix('m').and_then(|value| value.parse().ok()).ok_or(Fault::Expected(WHAT))?;
    let by = Selection { selector: None, values: [value..=value].into() };
    Ok(Multiplex { is_selector, by: Some(by) })
}

/// `24|16@1+`: the first bit, how many, the byte order and the sign.
fn layout(tokens: &mut Tokens<'_>) -> Result<(Layout, NumberKind), Fault> {
    let start = tokens.number("the first bit of a signal")?;
    tokens.mark('|', "a bar and the number of bits")?;
    let length = SignalBits::try_new(tokens.number("the number of bits of a signal")?).ok();
    let length = length.ok_or(Fault::Expected("a number of bits from 1 to 64"))?;
    tokens.mark('@', "@ and the byte order")?;
    let (order, number) = order_and_sign(tokens.word("the byte order and sign")?)?;
    let layout = Layout { start: Index::new(start), length, order };
    Ok((layout, number))
}

fn order_and_sign(word: &str) -> Result<(ByteOrder, NumberKind), Fault> {
    match word {
        "1+" => Ok((ByteOrder::Little, NumberKind::Unsigned)),
        "1-" => Ok((ByteOrder::Little, NumberKind::Signed)),
        "0+" => Ok((ByteOrder::Big, NumberKind::Unsigned)),
        "0-" => Ok((ByteOrder::Big, NumberKind::Signed)),
        _ => Err(Fault::Expected("0 or 1 with + or -")),
    }
}

/// `[0|8031.875]`; two equal limits stand for none.
fn limits(tokens: &mut Tokens<'_>) -> Result<Option<Limits>, Fault> {
    tokens.mark('[', "the limits in square brackets")?;
    let min = finite(tokens, "the least value")?;
    tokens.mark('|', "a bar")?;
    let max = finite(tokens, "the greatest value")?;
    tokens.mark(']', "a closing square bracket")?;
    Ok((min < max).then_some(Limits { min, max }))
}
