//! What a panel made from a text asks of a device: items it names, with values of the types the device tells. The app
//! knows no API crate for them.

use super::{Device, Value};
use crate::device;
use crate::value::{self, Style};
use std::sync::Arc;
use wire_weaver::by_path::{PathOp, Written, item_at, write_error};
use wire_weaver::call::Error;
use ww_self::{ApiItemKindOwned, ValueOwned};

impl Device {
    /// The device as a panel that follows the items `names` sees it, for [Items](crate::items::Items).
    #[must_use]
    pub fn wanting(mut self, names: Arc<[String]>) -> Self {
        self.wanted = names;
        self
    }

    /// The items a panel made from a text follows, by full name.
    pub fn wanted(&self) -> &[String] {
        &self.wanted
    }

    /// Reads the property `name`, not yet as its type: [Value::bytes] has what the device sent.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal, or a name its API lacks.
    pub async fn read_value(&self, name: &str) -> Result<Value, Error> {
        self.value(name, false).await
    }

    /// Writes `value`, of the type the device tells, to the property `name`.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal in words, or a name that is no property.
    pub async fn write_value(&self, name: &str, value: &ValueOwned) -> Result<(), Error> {
        let ids = self.ids(name)?;
        let model = &self.tagged.model;
        let Some(ApiItemKindOwned::Property { ty, .. }) = item_at(model, &ids).map(|item| &item.kind) else {
            return Err(Error::unimplemented(format!("{name} is no property")));
        };
        let op = PathOp::Write(value::encode(value, ty, model).map_err(Error::internal)?);
        let answer = device::request(self.api.clone(), self.target(), ids.clone(), op).await?;
        match answer.into_written()? {
            Written::Done => Ok(()),
            Written::Refused(bytes) => {
                let shown = value::refused(&bytes, write_error(model, &ids), model, Style::Rust).map_err(Error::internal)?;
                Err(Error::internal(format!("the device refused it: {}", shown.text)))
            }
        }
    }

    /// Calls the method `name`, which takes no arguments; what it answered, in words: "done" for a method that returns
    /// nothing.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal in words, or a name that is no method without arguments.
    pub async fn call_named(&self, name: &str) -> Result<String, Error> {
        let ids = self.ids(name)?;
        let model = &self.tagged.model;
        let return_ty = match item_at(model, &ids).map(|item| &item.kind) {
            Some(ApiItemKindOwned::Method { args, return_ty, .. }) if args.is_empty() => return_ty.as_ref(),
            _ => return Err(Error::unimplemented(format!("{name} is no method without arguments"))),
        };
        let bytes = self.bytes(name, PathOp::Call(Vec::new())).await?;
        let shown = value::show(&bytes, return_ty, model, Style::Rust).map_err(Error::internal)?;
        if shown.user_error {
            return Err(Error::internal(format!("the device refused it: {}", shown.text)));
        }
        Ok(shown.text)
    }
}
