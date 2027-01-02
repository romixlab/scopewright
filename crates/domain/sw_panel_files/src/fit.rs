//! Whether a part of a panel fits the item it names, as the connected device describes it.

use crate::number::{self, Measure};
use crate::value::{Place, found};
use sw_tree::{Path, value};
use wire_weaver::by_path::item_at;
use ww_panel::{ChoiceOptionOwned, KindOwned, Number, PanelOwned, ValueOwned as Constant};
use ww_self::{
    ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, Effects, FieldsOwned, FieldsValueOwned, PropertyAccess, TypeOwned, ValueOwned,
};

/// The limits that a panel gives a number, in the unit of the item.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Limits {
    /// The lower end.
    pub low: Option<f64>,
    /// The upper end.
    pub high: Option<f64>,
    /// The step between two values.
    pub step: Option<f64>,
}

impl Limits {
    /// Why `number` is outside of these, in words, with the symbol of its unit.
    pub fn refusal(&self, number: f64, symbol: &str) -> Option<String> {
        let said = |word: &str, end: f64| Some(format!("The panel allows {word} {end} {symbol}").trim_end().to_owned());
        match (self.low, self.high) {
            _ if number.is_nan() => Some("This is no number".to_owned()),
            (Some(low), _) if number < low => said("no less than", low),
            (_, Some(high)) if number > high => said("no more than", high),
            _ => None,
        }
    }
}

/// One value that a choice offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// The value it sets.
    pub value: ValueOwned,
    /// How it is called.
    pub label: String,
    /// What the API says of it.
    pub docs: String,
}

/// An item of a device as one part of a panel uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// Where its value is; `None` for a method.
    pub place: Option<Place>,
    /// What its numbers measure; `None` for what is no number.
    pub measure: Option<Measure>,
    /// How many decimals its numbers have.
    pub decimals: Option<u8>,
    /// What a write or a call of it does; empty when the device does not say.
    pub effects: Effects,
    /// What the API says of it.
    pub docs: String,
    /// It is a stream, of which the live tracks have no lane.
    pub is_stream: bool,
    /// Its value can be read.
    pub is_read: bool,
    /// The limits of the panel, in the unit of the item.
    pub limits: Limits,
    /// What a choice offers.
    pub offers: Vec<Offer>,
}

impl Fit {
    /// The type of its values; `None` for a method.
    pub fn ty(&self) -> Option<&TypeOwned> {
        self.place.as_ref().map(|place| &place.ty)
    }

    /// The symbol of its unit, empty for none.
    pub fn symbol(&self) -> String {
        self.measure.as_ref().map(Measure::symbol).unwrap_or_default()
    }
}

/// The item or the field `path` of the API `model`, as the part `kind` of `panel` uses it.
///
/// # Errors
///
/// Why it cannot, as a sentence for the person: the device has nothing of that path, or something of another type or unit.
pub fn fit(panel: &PanelOwned, kind: &KindOwned, path: &str, model: &ApiBundleOwned) -> Result<Fit, String> {
    let (item, place, docs) = found(path, model)?;
    let fit = described(item, (place, docs), model);
    match kind {
        KindOwned::Reading { warn_above, warn_below, .. } => {
            let fit = shown(path, fit)?;
            limits(panel, &fit, [*warn_below, *warn_above, None])?;
            Ok(fit)
        }
        KindOwned::Status { .. } => shown(path, fit),
        KindOwned::Progress { min, max, .. } => progress(panel, path, shown(path, fit)?, [*min, *max]),
        KindOwned::Chart { .. } => shown(path, fit).and_then(|fit| charted(path, fit, model)),
        KindOwned::Table { .. } => shown(path, fit),
        _ => control(panel, kind, path, (item, fit), model),
    }
}

/// The item `path` as the control `kind` sets or calls it.
fn control(
    panel: &PanelOwned,
    kind: &KindOwned,
    path: &str,
    (item, fit): (&ApiItemOwned, Fit),
    model: &ApiBundleOwned,
) -> Result<Fit, String> {
    if let Some(Place { item, field: Some(field), .. }) = &fit.place {
        return Err(format!("{field} is a field of {item}, and a panel sets a whole value only"));
    }
    match kind {
        KindOwned::Button { .. } => button(path, item, fit),
        KindOwned::Field { min, max, step, .. } | KindOwned::Slider { min, max, step, .. } => {
            numbered(panel, path, set(path, item, fit)?, [*min, *max, *step])
        }
        KindOwned::Switch { .. } => {
            let fit = set(path, item, fit)?;
            let is_bool = fit.ty().is_some_and(|ty| matches!(ty.get_in_line(model), Ok(TypeOwned::Bool)));
            is_bool.then_some(fit).ok_or_else(|| format!("{path} is not on or off, and a switch sets that"))
        }
        KindOwned::Choice { options, .. } => {
            let mut fit = set(path, item, fit)?;
            fit.offers = offers(panel, path, &fit, options, model)?;
            Ok(fit)
        }
        _ => Ok(fit),
    }
}

/// The item `path` of the API `model`.
///
/// # Errors
///
/// That the device has none, as a sentence.
pub fn item<'m>(path: &str, model: &'m ApiBundleOwned) -> Result<&'m ApiItemOwned, String> {
    let ids = Path::parse(path, model).map_err(|why| format!("The device has no {path}: {why}"))?;
    item_at(model, &ids.wire()).ok_or_else(|| format!("The device has no {path}"))
}

/// The type of the value at `path`; `None` for an item without one, or nothing of this path.
pub fn value_type(path: &str, model: &ApiBundleOwned) -> Option<TypeOwned> {
    Some(Place::find(path, model).ok()??.ty)
}

/// The value at `path` where it is of a property that can be read; `None` for any other.
pub fn readable(path: &str, model: &ApiBundleOwned) -> Option<Place> {
    let (item, place, _) = found(path, model).ok()?;
    let is_read = matches!(&item.kind, ApiItemKindOwned::Property { access, .. } if !matches!(access, PropertyAccess::WriteOnly));
    place.filter(|_| is_read)
}

/// What the API says of the value at `place` of `item`; `docs` are those of a field.
fn described(item: &ApiItemOwned, (place, docs): (Option<Place>, Option<String>), model: &ApiBundleOwned) -> Fit {
    let (is_stream, is_read) = match &item.kind {
        ApiItemKindOwned::Property { access, .. } => (false, !matches!(access, PropertyAccess::WriteOnly)),
        ApiItemKindOwned::Stream { is_up, .. } => (*is_up, *is_up),
        _ => (false, false),
    };
    let of_item = || item.docs.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ").trim().to_owned();
    let ty = place.as_ref().map(|place| &place.ty);
    Fit {
        measure: ty.and_then(|ty| Measure::of(ty, model)),
        decimals: ty.and_then(|ty| number::decimals(ty, model)),
        effects: item.effects(),
        docs: docs.filter(|docs| !docs.is_empty()).unwrap_or_else(of_item),
        is_stream,
        is_read,
        limits: Limits::default(),
        offers: Vec::new(),
        // last, as the lines above read its type
        place,
    }
}

/// `fit` for a part that shows its value.
fn shown(path: &str, fit: Fit) -> Result<Fit, String> {
    if fit.is_read {
        Ok(fit)
    } else {
        Err(format!("{path} has no value to show"))
    }
}

/// `fit` for a part that sets its value.
fn set(path: &str, item: &ApiItemOwned, fit: Fit) -> Result<Fit, String> {
    match &item.kind {
        ApiItemKindOwned::Property {
            access: PropertyAccess::ReadWrite { .. } | PropertyAccess::WriteOnly,
            ..
        } => Ok(fit),
        ApiItemKindOwned::Property { .. } => Err(format!("{path} can only be read")),
        _ => Err(format!("{path} is no property, and only a property can be set")),
    }
}

/// `fit` for a part that sets a number, within the lower end, the upper end and the step of the panel.
fn numbered(panel: &PanelOwned, path: &str, mut fit: Fit, ends: [Option<Number>; 3]) -> Result<Fit, String> {
    if fit.measure.is_none() {
        return Err(format!("{path} is no number, and a field sets one"));
    }
    fit.limits = limits(panel, &fit, ends)?;
    Ok(fit)
}

fn button(path: &str, item: &ApiItemOwned, fit: Fit) -> Result<Fit, String> {
    match &item.kind {
        ApiItemKindOwned::Method { args, .. } if args.is_empty() => Ok(fit),
        ApiItemKindOwned::Method { .. } => Err(format!("{path} takes arguments, which a button has not")),
        _ => Err(format!("{path} is no method, and a button calls one")),
    }
}

/// `fit` for a bar: from 0 when the panel does not say, and up to 100 % for a share.
fn progress(panel: &PanelOwned, path: &str, mut fit: Fit, [min, max]: [Option<Number>; 2]) -> Result<Fit, String> {
    let given = limits(panel, &fit, [min, max, None])?;
    let high = given.high.or_else(|| fit.symbol().is_empty().then_some(1.0));
    let Some(high) = high else {
        return Err(format!("{path} is in {}: a bar needs max, the value at its end", fit.symbol()));
    };
    fit.limits = Limits {
        low: Some(given.low.unwrap_or(0.0)),
        high: Some(high),
        step: None,
    };
    Ok(fit)
}

/// `fit` for a chart: numbers, or a stream of lists of them.
fn charted(path: &str, mut fit: Fit, model: &ApiBundleOwned) -> Result<Fit, String> {
    let of_list = fit.ty().filter(|_| fit.measure.is_none()).and_then(|ty| element(ty, model));
    if let Some((measure, decimals)) = of_list.map(|ty| (Measure::of(ty, model), number::decimals(ty, model))) {
        (fit.measure, fit.decimals) = (measure, decimals);
    }
    if fit.measure.is_none() {
        return Err(format!("{path} is no number, and a chart draws one"));
    }
    Ok(fit)
}

/// The type of the elements of a list type.
fn element<'m>(ty: &'m TypeOwned, model: &'m ApiBundleOwned) -> Option<&'m TypeOwned> {
    match ty.get_in_line(model).ok()? {
        TypeOwned::MaxLen { ty, .. } => element(ty, model),
        TypeOwned::Vec(ty) | TypeOwned::Array { ty, .. } => Some(ty),
        _ => None,
    }
}

/// The numbers that one value of a charted item holds, oldest first: one, or those of a list.
pub fn charted_numbers(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Vec<f64> {
    if let Some(number) = number::number(value, ty, model) {
        return vec![number];
    }
    let (Some(ty), ValueOwned::Vec(values) | ValueOwned::Array(values)) = (element(ty, model), value) else {
        return Vec::new();
    };
    values.iter().filter_map(|value| number::number(value, ty, model)).collect()
}

/// The `[low, high, step]` of a panel in the unit of the item.
fn limits(panel: &PanelOwned, fit: &Fit, [low, high, step]: [Option<Number>; 3]) -> Result<Limits, String> {
    let of = |given: Option<Number>| match (given, &fit.measure) {
        (None, _) => Ok(None),
        (Some(number), Some(measure)) => measure.constant(panel, &number).map(Some),
        (Some(number), None) => Err(format!("{} is a number, the item is none", number::with_unit(panel, &number))),
    };
    Ok(Limits { low: of(low)?, high: of(high)?, step: of(step)? })
}

/// What a choice offers: its own options, else the variants of the item's type.
fn offers(panel: &PanelOwned, path: &str, fit: &Fit, options: &[ChoiceOptionOwned], model: &ApiBundleOwned) -> Result<Vec<Offer>, String> {
    let Some(ty) = fit.ty() else {
        return Err(format!("{path} has no value to choose"));
    };
    let variants = variants(ty, model);
    if options.is_empty() {
        let none = || format!("{path} has no variants: the choice needs options");
        return if variants.is_empty() { Err(none()) } else { Ok(variants) };
    }
    let offer = |option: &ChoiceOptionOwned| {
        let value = constant(panel, &option.value, ty, model)?;
        let docs = variants.iter().find(|variant| variant.value == value).map(|variant| variant.docs.clone());
        let label = if option.label.is_empty() {
            constant_text(panel, &option.value)
        } else {
            option.label.clone()
        };
        Ok(Offer { value, label, docs: docs.unwrap_or_default() })
    };
    options.iter().map(offer).collect()
}

/// The variants without fields of an enum, as what a choice offers.
fn variants(ty: &TypeOwned, model: &ApiBundleOwned) -> Vec<Offer> {
    let Ok(TypeOwned::Enum(item)) = ty.get_in_line(model) else {
        return Vec::new();
    };
    let plain = item.variants.iter().filter(|variant| matches!(variant.fields, FieldsOwned::Unit));
    plain
        .map(|variant| Offer {
            value: ValueOwned::Enum { variant: variant.ident.clone(), fields: FieldsValueOwned::Unit },
            label: variant.ident.clone(),
            docs: variant.docs.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ").trim().to_owned(),
        })
        .collect()
}

/// The constant `given` of `panel` as a value of type `ty`.
///
/// # Errors
///
/// Why it is none, in words.
pub fn constant(panel: &PanelOwned, given: &Constant, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<ValueOwned, String> {
    match (given, ty.get_in_line(model)) {
        (Constant::Bool(on), Ok(TypeOwned::Bool)) => Ok(ValueOwned::Bool(*on)),
        (Constant::Number(number), _) => {
            if let Some(measure) = Measure::of(ty, model) {
                // tells of a missing or wrong unit before the number is read as one of the item
                measure.constant(panel, number)?;
            }
            number::typed(&number::with_unit(panel, number), ty, model)
        }
        (Constant::Text(text), Ok(TypeOwned::String)) => Ok(ValueOwned::String(text.clone())),
        (Constant::Text(text), Ok(TypeOwned::Enum(_))) => variants(ty, model)
            .into_iter()
            .find(|variant| variant.label == *text)
            .map(|variant| variant.value)
            .ok_or_else(|| format!("{text} is none of the values the item has")),
        _ => Err(format!("{} is of another type than the item", constant_text(panel, given))),
    }
}

/// The constant `given` of `panel` as a person reads it.
pub(crate) fn constant_text(panel: &PanelOwned, given: &Constant) -> String {
    match given {
        Constant::Bool(true) => "on".to_owned(),
        Constant::Bool(false) => "off".to_owned(),
        Constant::Number(number) => number::with_unit(panel, number),
        Constant::Text(text) => text.clone(),
        Constant::Missing | Constant::Unknown(_) => "no value".to_owned(),
    }
}

/// `value` of an item as a person reads it, without its unit when it is a number.
pub fn text_of(value: &ValueOwned, fit: &Fit, digits: Option<u8>, model: &ApiBundleOwned) -> String {
    let Some(ty) = fit.ty() else {
        return String::new();
    };
    if fit.measure.is_some()
        && let Some(number) = number::number(value, ty, model)
    {
        return number::shown(number, digits, fit.decimals);
    }
    match value {
        ValueOwned::Bool(on) => if *on { "on" } else { "off" }.to_owned(),
        ValueOwned::String(text) => text.clone(),
        ValueOwned::Option(None) => "none".to_owned(),
        ValueOwned::Enum { variant, fields: FieldsValueOwned::Unit } => variant.clone(),
        // the unit of an AnyQuantity comes with its value
        value => ww_quantity::DynQuantity::from_value(value, ty, model)
            .map(|quantity| quantity.to_string())
            .or_else(|| value::text_of(value, ty, model).ok())
            .unwrap_or_else(|| "a value without a text".to_owned()),
    }
}
