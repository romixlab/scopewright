//! What a person fills in to call a method, write a property or send to a sink: one [Field] per value, shaped by its
//! type. A bool is a check box, an enum a choice of its variants with their fields, a struct its fields, an `Option`
//! a switch with the inner field, and any other type, a quantity among them, a Rust expression: `q!(120 Ω)`.
//!
//! What a person reads beside a field comes from the model too: its name in [words], its doc comment ([docs]), and the
//! [Hint] of its type, a unit and a range. A model comes from a device or a module, so its size has limits; past one
//! there is a [FormError] in place of the form.

mod hint;

pub use hint::{Hint, docs, label, words};

use eventfull_module_api::misleads;
use sw_tree::value::{self, ValueError};
use ww_self::units::wrapper_of;
use ww_self::{
    ApiBundleOwned, ArgumentOwned, FieldOwned, FieldsOwned, FieldsValueOwned, ItemEnumOwned, ItemStructOwned, TypeOwned, ValueOwned,
};

/// Most fields of one value's form: the fields of nested variants count too.
pub const FIELDS_MAX: usize = 256;
/// Most fields that lie in each other.
pub const DEPTH_MAX: usize = 16;
/// Most variants of an enum a person chooses from.
pub const VARIANTS_MAX: usize = 1024;
/// Longest name of a field or a variant, in bytes.
pub const NAME_MAX: usize = 128;
/// Longest doc comment of a field or a variant, in bytes.
pub const DOCS_MAX: usize = 8192;
/// Most characters of a reason that repeats text of the model.
const WHY_MAX: usize = 300;

/// What a person fills in for one value.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// A bool.
    Bool(bool),
    /// An enum: the variant chosen and its fields.
    Choice(Choice),
    /// A struct of fields, each with its own field; not a quantity, which is written whole.
    Group(Group),
    /// An `Option`: the inner field while it is `Some`.
    Maybe {
        /// The type inside.
        some_ty: TypeOwned,
        /// The inner field, `None` for `None`.
        inner: Option<Box<Field>>,
    },
    /// Any other type, as a Rust expression.
    Text {
        /// Its type.
        ty: TypeOwned,
        /// What the person wrote.
        text: String,
        /// What its type says of the numbers it takes.
        hint: Hint,
    },
}

/// An enum's variant chosen, with its fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// The enum.
    pub item: ItemEnumOwned,
    /// The name of the variant chosen.
    pub variant: String,
    /// The variant's fields, each with its name: "0", "1" for unnamed ones.
    pub fields: Vec<(String, Field)>,
    /// Whether the fields have names of their own.
    pub named: bool,
}

/// A struct's fields, each filled in on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The struct.
    pub item: ItemStructOwned,
    /// The fields, each with its name: "0", "1" for unnamed ones.
    pub fields: Vec<(String, Field)>,
    /// Whether the fields have names of their own.
    pub named: bool,
}

/// Why a form could not be made.
#[derive(Debug)]
pub enum FormError {
    /// A type of it has no default value.
    Value(ValueError),
    /// The type does not fit the model, or the model is past a limit: [FIELDS_MAX], [DEPTH_MAX], [VARIANTS_MAX],
    /// [NAME_MAX] or [DOCS_MAX].
    Model(String),
}

impl core::fmt::Display for FormError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Value(error) => write!(f, "{error}"),
            Self::Model(why) => write!(f, "no form for this type: {why}"),
        }
    }
}

impl std::error::Error for FormError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Value(error) => Some(error),
            Self::Model(_) => None,
        }
    }
}

impl From<ValueError> for FormError {
    fn from(error: ValueError) -> Self {
        Self::Value(error)
    }
}

impl Field {
    /// A field for a value of `ty`, holding its default.
    ///
    /// # Errors
    ///
    /// [FormError] for a type without a default, not in `model` or past a limit.
    pub fn new(ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Self, FormError> {
        Self::within(ty, None, model, &mut Room::default())
    }

    /// A field for a value of `ty`, holding `value`.
    ///
    /// # Errors
    ///
    /// [FormError] for a value that is not of `ty` or has no text, and as [Self::new].
    pub fn of_value(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Self, FormError> {
        Self::within(ty, Some(value), model, &mut Room::default())
    }

    /// A field for a value of `ty`, holding `given` or else the default.
    fn within(ty: &TypeOwned, given: Option<&ValueOwned>, model: &ApiBundleOwned, room: &mut Room) -> Result<Self, FormError> {
        room.enter()?;
        let field = Self::shaped(ty, given, model, room)?;
        room.leave();
        Ok(field)
    }

    fn shaped(ty: &TypeOwned, given: Option<&ValueOwned>, model: &ApiBundleOwned, room: &mut Room) -> Result<Self, FormError> {
        match (ty.get_in_line(model).map_err(|error| refused(&error))?, given) {
            (TypeOwned::Bool, None) => Ok(Self::Bool(false)),
            (TypeOwned::Bool, Some(ValueOwned::Bool(on))) => Ok(Self::Bool(*on)),
            (TypeOwned::Enum(item), _) => Self::choice((ty, item), given, model, room),
            (TypeOwned::Option { some_ty }, _) => Self::maybe((ty, some_ty), given, model, room),
            (TypeOwned::Struct(item), _) if is_group(ty, item, model) => Self::group((ty, item), given, model, room),
            _ => Self::text(ty, given, model),
        }
    }

    /// The choice between the variants of `item`, at `given` or the first one. An enum without variants is a text.
    fn choice(
        (ty, item): (&TypeOwned, &ItemEnumOwned),
        given: Option<&ValueOwned>,
        model: &ApiBundleOwned,
        room: &mut Room,
    ) -> Result<Self, FormError> {
        let at = match given {
            None => item.variants.first().map(|first| (first.ident.as_str(), None)),
            Some(ValueOwned::Enum { variant, fields }) => Some((variant.as_str(), Some(fields))),
            Some(_) => None,
        };
        match at {
            Some((variant, fields)) => Ok(Self::Choice(Choice::of(item, (variant, fields), model, room)?)),
            None => Self::text(ty, given, model),
        }
    }

    /// A value of `some_ty` that may be there: as `given` says, or not.
    fn maybe(
        (ty, some_ty): (&TypeOwned, &TypeOwned),
        given: Option<&ValueOwned>,
        model: &ApiBundleOwned,
        room: &mut Room,
    ) -> Result<Self, FormError> {
        let inner = match given {
            None | Some(ValueOwned::Option(None)) => None,
            Some(ValueOwned::Option(Some(value))) => Some(Box::new(Self::within(some_ty, Some(value), model, room)?)),
            Some(_) => return Self::text(ty, given, model),
        };
        Ok(Self::Maybe { some_ty: some_ty.clone(), inner })
    }

    /// The fields of `item`, each as `given` has it or at its default.
    fn group(
        (ty, item): (&TypeOwned, &ItemStructOwned),
        given: Option<&ValueOwned>,
        model: &ApiBundleOwned,
        room: &mut Room,
    ) -> Result<Self, FormError> {
        let fields = match given {
            None => None,
            Some(ValueOwned::Struct { fields }) => Some(fields),
            Some(_) => return Self::text(ty, given, model),
        };
        Ok(Self::Group(Group::of(item, fields, model, room)?))
    }

    fn text(ty: &TypeOwned, given: Option<&ValueOwned>, model: &ApiBundleOwned) -> Result<Self, FormError> {
        let text = match given {
            Some(value) => value::text_of(value, ty, model)?,
            None => value::default_text(ty, model)?,
        };
        Ok(Self::Text { ty: ty.clone(), text, hint: Hint::of(ty, model) })
    }

    /// The field at the default of its type.
    ///
    /// # Errors
    ///
    /// As [Self::new].
    pub fn initial(&self, model: &ApiBundleOwned) -> Result<Self, FormError> {
        let room = &mut Room::default();
        Ok(match self {
            Self::Bool(_) => Self::Bool(false),
            Self::Choice(choice) => {
                let first = choice.item.variants.first().map_or(choice.variant.as_str(), |first| first.ident.as_str());
                Self::Choice(Choice::of(&choice.item, (first, None), model, room)?)
            }
            Self::Group(group) => Self::Group(Group::of(&group.item, None, model, room)?),
            Self::Maybe { some_ty, .. } => Self::Maybe { some_ty: some_ty.clone(), inner: None },
            Self::Text { ty, .. } => Self::text(ty, None, model)?,
        })
    }

    /// The value in a few words, as a tooltip names a default: "on", "Comma", "none", "5 ms".
    pub fn brief(&self, model: &ApiBundleOwned) -> String {
        let all = |fields: &[(String, Self)]| {
            let each = fields.iter().map(|(name, field)| format!("{}: {}", words(name), field.brief(model)));
            each.collect::<Vec<_>>().join(", ")
        };
        match self {
            Self::Bool(on) => if *on { "on" } else { "off" }.to_owned(),
            Self::Choice(choice) if choice.fields.is_empty() => label(&choice.variant),
            Self::Choice(choice) => format!("{} ({})", label(&choice.variant), all(&choice.fields)),
            Self::Group(group) => all(&group.fields),
            Self::Maybe { inner: None, .. } => "none".to_owned(),
            Self::Maybe { inner: Some(inner), .. } => inner.brief(model),
            Self::Text { .. } => self.plain(model).unwrap_or_default(),
        }
    }

    /// The text of a [Field::Text] without Rust's signs: `5 ms` for `q!(5 ms)`, `a;b` for `"a;b"`. `None` for any other
    /// field.
    pub fn plain(&self, model: &ApiBundleOwned) -> Option<String> {
        let Self::Text { ty, text, .. } = self else { return None };
        if is_string(ty, model)
            // of any length: one that is too long is shown as written too
            && let Ok(ValueOwned::String(text)) = value::parse(text, &TypeOwned::String, model)
        {
            return Some(text);
        }
        let Some(quantity) = text.strip_prefix("q!(").and_then(|text| text.strip_suffix(')')) else {
            return Some(text.clone());
        };
        let quoted = quantity.strip_prefix('"').and_then(|text| text.strip_suffix('"'));
        Some(quoted.unwrap_or(quantity).to_owned())
    }

    /// Takes `plain` for the text of a [Field::Text], as [Self::plain] writes it. A text that is no value stays as it is
    /// written, and [Self::value] says why.
    pub fn set_plain(&mut self, plain: &str, model: &ApiBundleOwned) {
        let Self::Text { ty, text, .. } = self else { return };
        if is_string(ty, model) {
            *text = format!("{plain:?}");
            return;
        }
        let forms = [plain.to_owned(), format!("q!({plain})"), format!("q!({plain:?})")];
        let read = forms.into_iter().find(|text| value::parse(text, ty, model).is_ok());
        *text = read.unwrap_or_else(|| plain.to_owned());
    }

    /// The value filled in.
    ///
    /// # Errors
    ///
    /// [ValueError] for text that is no value of its type.
    pub fn value(&self, model: &ApiBundleOwned) -> Result<ValueOwned, ValueError> {
        Ok(match self {
            Self::Bool(on) => ValueOwned::Bool(*on),
            Self::Choice(choice) => choice.value(model)?,
            Self::Group(group) => ValueOwned::Struct { fields: values_of(&group.fields, group.named, model)? },
            Self::Maybe { inner, .. } => ValueOwned::Option(match inner {
                Some(inner) => Some(Box::new(inner.value(model)?)),
                None => None,
            }),
            Self::Text { ty, text, .. } => value::parse(text, ty, model)?,
        })
    }

    /// Switches an `Option` to `Some` with the default inside, or to `None`.
    ///
    /// # Errors
    ///
    /// [FormError] when the inner type has no default.
    pub fn set_some(&mut self, some: bool, model: &ApiBundleOwned) -> Result<(), FormError> {
        if let Self::Maybe { some_ty, inner } = self {
            *inner = if some { Some(Box::new(Self::new(some_ty, model)?)) } else { None };
        }
        Ok(())
    }
}

impl Choice {
    /// The variant of `item` of this name, with the values given for its fields or else their defaults.
    fn of(
        item: &ItemEnumOwned,
        (variant, given): (&str, Option<&FieldsValueOwned>),
        model: &ApiBundleOwned,
        room: &mut Room,
    ) -> Result<Self, FormError> {
        if item.variants.len() > VARIANTS_MAX {
            return Err(FormError::Model(format!("a choice of more than {VARIANTS_MAX}")));
        }
        for variant in &item.variants {
            check(&variant.ident, &variant.docs)?;
        }
        let def = item.variants.iter().find(|v| v.ident == variant);
        let def = def.ok_or_else(|| refused(&format!("{} has no variant {variant}", item.ident)))?;
        let (named, fields) = fields_of(&def.fields, given, model, room)?;
        Ok(Self { item: item.clone(), variant: variant.to_owned(), fields, named })
    }

    /// The doc comments of the variant chosen's fields, in the order of [Self::fields].
    pub fn field_docs(&self) -> impl Iterator<Item = String> {
        let chosen = self.item.variants.iter().find(|variant| variant.ident == self.variant);
        defs_of(chosen.map_or(&FieldsOwned::Unit, |variant| &variant.fields)).map(|(_, def)| docs(&def.docs))
    }

    /// The names of the enum's variants, in order.
    pub fn variants(&self) -> impl Iterator<Item = &str> {
        self.item.variants.iter().map(|variant| variant.ident.as_str())
    }

    /// Chooses `variant`, its fields at their defaults; the same variant keeps its fields.
    ///
    /// # Errors
    ///
    /// [FormError] when the enum has no such variant or a field no default.
    pub fn choose(&mut self, variant: &str, model: &ApiBundleOwned) -> Result<(), FormError> {
        if variant != self.variant {
            *self = Self::of(&self.item, (variant, None), model, &mut Room::default())?;
        }
        Ok(())
    }

    fn value(&self, model: &ApiBundleOwned) -> Result<ValueOwned, ValueError> {
        Ok(ValueOwned::Enum {
            variant: self.variant.clone(),
            fields: values_of(&self.fields, self.named, model)?,
        })
    }
}

impl Group {
    /// The struct `item`, with the values given for its fields or else their defaults.
    fn of(item: &ItemStructOwned, given: Option<&FieldsValueOwned>, model: &ApiBundleOwned, room: &mut Room) -> Result<Self, FormError> {
        let (named, fields) = fields_of(&item.fields, given, model, room)?;
        Ok(Self { item: item.clone(), fields, named })
    }

    /// The struct that `bytes` describe, as `ww_api::type_bundle!` writes them, at the defaults of its types; and the
    /// model its fields are read with.
    ///
    /// # Errors
    ///
    /// [FormError] for bytes that are no model or describe no struct of named fields, and as [Field::new].
    pub fn described(bytes: &[u8]) -> Result<(Self, ApiBundleOwned), FormError> {
        let mut model = ww_self::snapshot::decode(bytes).map_err(|error| refused(&error))?;
        // everything that walks the types relies on this check: indices, cycles, depth, generic uses
        ww_self::generics::prepare(&mut model).map_err(|error| refused(&error))?;
        let group = match model.described_type() {
            Some((_, TypeOwned::Struct(item))) if matches!(item.fields, FieldsOwned::Named(_)) => {
                Self::of(item, None, &model, &mut Room::default())?
            }
            _ => return Err(FormError::Model("it describes no struct of named fields".to_owned())),
        };
        Ok((group, model))
    }

    /// The type and the doc comment of each field, in the order of [Self::fields].
    pub fn defs(&self) -> impl Iterator<Item = (&TypeOwned, String)> {
        defs_of(&self.item.fields).map(|(_, def)| (&def.ty, docs(&def.docs)))
    }
}

/// How much more a form may hold.
struct Room {
    fields: usize,
    depth: usize,
}

impl Default for Room {
    fn default() -> Self {
        Self { fields: FIELDS_MAX, depth: DEPTH_MAX }
    }
}

impl Room {
    /// Takes the room of one field, and goes into it.
    fn enter(&mut self) -> Result<(), FormError> {
        let fields = self.fields.checked_sub(1);
        self.fields = fields.ok_or_else(|| FormError::Model(format!("more than {FIELDS_MAX} fields")))?;
        let depth = self.depth.checked_sub(1);
        self.depth = depth.ok_or_else(|| FormError::Model(format!("fields nested more than {DEPTH_MAX} deep")))?;
        Ok(())
    }

    /// Goes out of the field entered last.
    const fn leave(&mut self) {
        self.depth += 1;
    }
}

/// `why` as a [FormError]: a text that may repeat names of the model, so it is cut and what misleads taken out.
fn refused(why: &impl ToString) -> FormError {
    let why = why.to_string();
    FormError::Model(why.chars().filter(|c| !misleads(*c)).take(WHY_MAX).collect())
}

/// Refuses a name or a doc comment past its limit, and a name with characters a person does not see.
fn check(name: &str, docs: &[String]) -> Result<(), FormError> {
    if name.len() > NAME_MAX {
        return Err(refused(&format!("a name longer than {NAME_MAX} bytes: {name}")));
    }
    if name.chars().any(misleads) {
        return Err(refused(&format!("a name with hidden characters: {name}")));
    }
    if docs.iter().map(String::len).sum::<usize>() > DOCS_MAX {
        return Err(FormError::Model(format!("the text about {name} is longer than {DOCS_MAX} bytes")));
    }
    Ok(())
}

/// Whether `ty` is a text, of a limited length or not.
fn is_string(ty: &TypeOwned, model: &ApiBundleOwned) -> bool {
    match ty.get_in_line(model) {
        Ok(TypeOwned::String) => true,
        Ok(TypeOwned::MaxLen { ty, .. }) => matches!(ty.get_in_line(model), Ok(TypeOwned::String)),
        _ => false,
    }
}

/// Whether the struct `item` of type `ty` gets an editor per field: one with fields that is no quantity.
fn is_group(ty: &TypeOwned, item: &ItemStructOwned, model: &ApiBundleOwned) -> bool {
    !is_whole(ty, model) && !matches!(item.fields, FieldsOwned::Unit)
}

/// Whether a struct of type `ty` is written whole: a quantity, or a number of `exact_units` (`Fixed`, `Index`).
fn is_whole(ty: &TypeOwned, model: &ApiBundleOwned) -> bool {
    ww_quantity::unit_of(ty, model).is_some() || ww_quantity::is_any_quantity(ty, model) || wrapper_of(ty, model).is_some()
}

/// The fields of `defs` that hold a value, each with its place: a flag holds none.
fn defs_of(defs: &FieldsOwned) -> impl Iterator<Item = (usize, &FieldOwned)> {
    let defs: &[FieldOwned] = match defs {
        FieldsOwned::Named(defs) | FieldsOwned::Unnamed(defs) => defs,
        FieldsOwned::Unit => &[],
    };
    defs.iter().enumerate().filter(|(_, def)| !def.is_flag())
}

/// A field for each of `defs`, holding its value in `given` or else its default, with whether they are named.
fn fields_of(
    defs: &FieldsOwned,
    given: Option<&FieldsValueOwned>,
    model: &ApiBundleOwned,
    room: &mut Room,
) -> Result<(bool, Vec<(String, Field)>), FormError> {
    let mut fields = Vec::new();
    for (at, def) in defs_of(defs) {
        let name = def.ident.clone().unwrap_or_else(|| at.to_string());
        check(&name, &def.docs)?;
        let value = match given {
            None => None,
            Some(FieldsValueOwned::Named(values)) => values.iter().find(|(given, _)| *given == name).map(|(_, value)| value),
            // the values are in the order of the fields that hold one
            Some(FieldsValueOwned::Unnamed(values)) => values.get(fields.len()),
            Some(FieldsValueOwned::Unit) => None,
        };
        if given.is_some() && value.is_none() {
            return Err(refused(&format!("the value has no field {name}")));
        }
        fields.push((name, Field::within(&def.ty, value, model, room)?));
    }
    Ok((matches!(defs, FieldsOwned::Named(_)), fields))
}

/// The values of `fields`, named or not.
fn values_of(fields: &[(String, Field)], named: bool, model: &ApiBundleOwned) -> Result<FieldsValueOwned, ValueError> {
    Ok(if fields.is_empty() {
        FieldsValueOwned::Unit
    } else if named {
        let named = fields.iter().map(|(name, field)| Ok((name.clone(), field.value(model)?)));
        FieldsValueOwned::Named(named.collect::<Result<_, ValueError>>()?)
    } else {
        let unnamed = fields.iter().map(|(_, field)| field.value(model));
        FieldsValueOwned::Unnamed(unnamed.collect::<Result<_, ValueError>>()?)
    })
}

/// The form of a call: one field per argument, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// The argument names and their fields.
    pub fields: Vec<(String, Field)>,
}

impl Form {
    /// The form of the arguments `args`, each at its default.
    ///
    /// # Errors
    ///
    /// [FormError] for an argument without a default.
    pub fn of_args(args: &[ArgumentOwned], model: &ApiBundleOwned) -> Result<Self, FormError> {
        let fields = args.iter().map(|arg| Ok((arg.ident.clone(), Field::new(&arg.ty, model)?)));
        Ok(Self { fields: fields.collect::<Result<_, FormError>>()? })
    }

    /// The bytes of the arguments filled in, for a call of `args`.
    ///
    /// # Errors
    ///
    /// [ValueError] for a field that holds no value of its type.
    pub fn encode(&self, args: &[ArgumentOwned], model: &ApiBundleOwned) -> Result<Vec<u8>, ValueError> {
        let values = self.fields.iter().map(|(_, field)| field.value(model)).collect::<Result<Vec<_>, _>>()?;
        value::encode_args(&values, args, model)
    }

    /// The arguments filled in, for a call of `args`, as Rust: `mode: Mode::Fast, limit: None`.
    ///
    /// # Errors
    ///
    /// [ValueError] for a field that holds no value of its type.
    pub fn text(&self, args: &[ArgumentOwned], model: &ApiBundleOwned) -> Result<String, ValueError> {
        let texts = self.fields.iter().zip(args).map(|((name, field), arg)| {
            let value = field.value(model)?;
            Ok(format!("{name}: {}", value::text_of(&value, &arg.ty, model)?))
        });
        Ok(texts.collect::<Result<Vec<_>, ValueError>>()?.join(", "))
    }
}
