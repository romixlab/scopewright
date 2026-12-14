//! `library`: the I2C transaction lists saved per bus (I2C-1), in the library's I2C folder of `sw_i2c`'s shelf.
// TODO(PLAT-12): serve the decoders from sw_decode once the decoder contract exists (DEC-1).
// TODO(PLAT-12): serve the register maps from sw_regmap once it models bit fields, enumerations and scaling.

#[cfg(not(target_arch = "wasm32"))]
use crate::lock::locked;
use crate::shared::Shared;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_library_api::{DecoderDetailOwned, DecoderInfoOwned, I2C_LISTS_MAX, I2cListOwned, LibraryError, RegmapInfoOwned, RegmapPageOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a library command answers.
type Reply<T> = Result<T, CallError<LibraryError>>;

/// The `library` area, as [Commands](crate::Commands) serves it.
pub struct LibraryArea<'a> {
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web build has no folders to read"))]
    shared: &'a Arc<Shared>,
}

impl<'a> LibraryArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }

    /// The shelf of the saved I2C lists, or why there is none.
    #[cfg(not(target_arch = "wasm32"))]
    fn shelf(&self) -> Reply<sw_i2c::Shelf> {
        let files = locked(&self.shared.files).clone();
        let files = files.ok_or_else(|| Error::unavailable("no folder for saved I2C lists"))?;
        Ok(sw_i2c::Shelf::new(files.folders().i2c_lists()))
    }
}

/// The bus `bus` names.
#[cfg(not(target_arch = "wasm32"))]
fn bus(bus: &SourceRefOwned) -> Reply<sw_i2c::Bus> {
    sw_i2c::Bus::new(&bus.role.0, &bus.path).map_err(|_| CallError::Api(LibraryError::BadBus))
}

/// The library's error for `e`.
#[cfg(not(target_arch = "wasm32"))]
fn api(e: &sw_i2c::ShelfError) -> CallError<LibraryError> {
    CallError::Api(match e {
        sw_i2c::ShelfError::BadBus => LibraryError::BadBus,
        sw_i2c::ShelfError::Io(_) => LibraryError::Io,
        sw_i2c::ShelfError::NotAList(_) | sw_i2c::ShelfError::TooMany => LibraryError::NotAList,
    })
}

#[cfg(not(target_arch = "wasm32"))]
impl LibraryArea<'_> {
    fn lists(&self) -> Reply<MaxLen<Vec<SourceRefOwned>, I2C_LISTS_MAX>> {
        let buses = self.shelf()?.buses().map_err(|e| api(&e))?;
        let refs = buses.iter().filter_map(|bus| {
            let role = sw_api_types::RoleOwned(MaxLen::new(bus.role().to_owned()).ok()?);
            Some(SourceRefOwned { role, path: MaxLen::new(bus.path().to_owned()).ok()? })
        });
        Ok(MaxLen::new(refs.collect()).expect("the shelf lists at most I2C_LISTS_MAX buses"))
    }

    fn list(&self, of: &SourceRefOwned) -> Reply<I2cListOwned> {
        self.shelf()?.read(&bus(of)?).map_err(|e| api(&e))
    }

    fn save(&self, of: &SourceRefOwned, list: &I2cListOwned) -> Reply<()> {
        self.shelf()?.save(&bus(of)?, list).map_err(|e| api(&e))
    }
}

/// Why the web build answers no saved I2C list.
#[cfg(target_arch = "wasm32")]
fn no_files<T>() -> Reply<T> {
    Err(Error::unavailable("saved I2C lists are files, which the web build has none of").into())
}

#[cfg(target_arch = "wasm32")]
impl LibraryArea<'_> {
    fn lists(&self) -> Reply<MaxLen<Vec<SourceRefOwned>, I2C_LISTS_MAX>> {
        no_files()
    }

    fn list(&self, _of: &SourceRefOwned) -> Reply<I2cListOwned> {
        no_files()
    }

    fn save(&self, _of: &SourceRefOwned, _list: &I2cListOwned) -> Reply<()> {
        no_files()
    }
}

impl sw_library_api::Library for LibraryArea<'_> {
    async fn decoders(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<DecoderInfoOwned>, 256>> {
        Err(Error::unimplemented("library.decoders").into())
    }

    async fn decoder(&self, _cx: &CallContext, _id: MaxLen<String, 64>) -> Reply<DecoderDetailOwned> {
        Err(Error::unimplemented("library.decoder").into())
    }

    async fn regmaps(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<RegmapInfoOwned>, 256>> {
        Err(Error::unimplemented("library.regmaps").into())
    }

    async fn regmap(
        &self,
        _cx: &CallContext,
        _id: MaxLen<String, 64>,
        _from: Option<MaxLen<String, 64>>,
    ) -> Reply<RegmapPageOwned> {
        Err(Error::unimplemented("library.regmap").into())
    }

    async fn i2c_lists(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<SourceRefOwned>, I2C_LISTS_MAX>> {
        self.lists()
    }

    async fn i2c_list(&self, _cx: &CallContext, bus: SourceRefOwned) -> Reply<I2cListOwned> {
        self.list(&bus)
    }

    async fn save_i2c_list(&self, _cx: &CallContext, bus: SourceRefOwned, list: I2cListOwned) -> Reply<()> {
        self.save(&bus, &list)
    }
}
