//! What a person fills in to call a method, write a property or send to a sink: one [Field] per value, shaped by its
//! type. A bool is a check box, an enum a choice of its variants with their fields, an `Option` a switch with the
//! inner field, and any other type JSON text.

use crate::value::{self, ValueError};
use ww_self::{ApiBundleOwned, ArgumentOwned, FieldsOwned, FieldsValueOwned, ItemEnumOwned, TypeOwned, ValueOwned};

/// Most fields of one value's form: the fields of nested variants count too.
pub const FIELDS_MAX: usize = 256;

/// What a person fills in for one value.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// A bool.
    Bool(bool),
    /// An enum: the variant chosen and its fields.
    Choice(Choice),
    /// An `Option`: the inner field while it is `Some`.
    Maybe {
        /// The type inside.
        some_ty: TypeOwned,
        /// The inner field, `None` for `None`.
        inner: Option<Box<Field>>,
    },
    /// Any other type, as JSON text.
    Text {
        /// Its type.
        ty: TypeOwned,
        /// What the person wrote.
        text: String,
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

/// Why a form could not be made.
#[derive(Debug)]
pub enum FormError {
    /// A type of it has no default value.
    Value(ValueError),
    /// The type does not fit the model, or nests deeper than [FIELDS_MAX] fields.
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
    /// [FormError] for a type without a default or not in `model`.
    pub fn new(ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Self, FormError> {
        let mut budget = FIELDS_MAX;
        Self::within(ty, model, &mut budget)
    }

    fn within(ty: &TypeOwned, model: &ApiBundleOwned, budget: &mut usize) -> Result<Self, FormError> {
        *budget = budget.checked_sub(1).ok_or_else(|| FormError::Model(format!("more than {FIELDS_MAX} fields")))?;
        let inline = ty.get_in_line(model).map_err(|error| FormError::Model(error.to_string()))?;
        Ok(match inline {
            TypeOwned::Bool => Self::Bool(false),
            TypeOwned::Enum(item) => match item.variants.first() {
                Some(first) => Self::Choice(Choice::of(item, &first.ident.clone(), model, budget)?),
                None => Self::text(ty, model)?,
            },
            TypeOwned::Option { some_ty } => Self::Maybe { some_ty: (**some_ty).clone(), inner: None },
            _ => Self::text(ty, model)?,
        })
    }

    fn text(ty: &TypeOwned, model: &ApiBundleOwned) -> Result<Self, FormError> {
        Ok(Self::Text { ty: ty.clone(), text: value::default_text(ty, model)? })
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
            Self::Maybe { inner, .. } => ValueOwned::Option(match inner {
                Some(inner) => Some(Box::new(inner.value(model)?)),
                None => None,
            }),
            Self::Text { ty, text } => value::parse(text, ty, model)?,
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
    fn of(item: &ItemEnumOwned, variant: &str, model: &ApiBundleOwned, budget: &mut usize) -> Result<Self, FormError> {
        let def = item.variants.iter().find(|v| v.ident == variant);
        let def = def.ok_or_else(|| FormError::Model(format!("{} has no variant {variant}", item.ident)))?;
        let (named, defs) = match &def.fields {
            FieldsOwned::Named(defs) => (true, defs.as_slice()),
            FieldsOwned::Unnamed(defs) => (false, defs.as_slice()),
            FieldsOwned::Unit => (false, &[][..]),
        };
        let mut fields = Vec::with_capacity(defs.len());
        for (at, def) in defs.iter().enumerate() {
            let name = def.ident.clone().unwrap_or_else(|| at.to_string());
            fields.push((name, Field::within(&def.ty, model, budget)?));
        }
        Ok(Self { item: item.clone(), variant: variant.to_owned(), fields, named })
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
            let mut budget = FIELDS_MAX;
            *self = Self::of(&self.item, variant, model, &mut budget)?;
        }
        Ok(())
    }

    fn value(&self, model: &ApiBundleOwned) -> Result<ValueOwned, ValueError> {
        let fields = if self.fields.is_empty() {
            FieldsValueOwned::Unit
        } else if self.named {
            let named = self.fields.iter().map(|(name, field)| Ok((name.clone(), field.value(model)?)));
            FieldsValueOwned::Named(named.collect::<Result<_, ValueError>>()?)
        } else {
            let unnamed = self.fields.iter().map(|(_, field)| field.value(model));
            FieldsValueOwned::Unnamed(unnamed.collect::<Result<_, ValueError>>()?)
        };
        Ok(ValueOwned::Enum { variant: self.variant.clone(), fields })
    }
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
}
