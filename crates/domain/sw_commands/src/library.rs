//! `library`: the I2C transaction lists saved per bus (I2C-1), in the library's I2C folder of `sw_i2c`'s shelf; the
//! decoders, the register maps and the boards from their own modules.

use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_library_api::{
    BOARDS_MAX, BoardDetailOwned, BoardInfoOwned, BoardPinsPageOwned, CHIPS_AT_MAX, DecoderDetailOwned, DecoderInfoOwned, I2C_LISTS_MAX,
    I2cListOwned, LibraryError, RegmapInfoOwned, RegmapPageOwned, UsualChipOwned,
};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a library command answers.
type Reply<T> = Result<T, CallError<LibraryError>>;

/// The `library` area, as [Commands](crate::Commands) serves it.
pub struct LibraryArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LibraryArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The shelf of the saved I2C lists, or why there is none.
    #[cfg(not(target_arch = "wasm32"))]
    fn shelf(&self) -> Reply<sw_i2c::Shelf> {
        let files = locked(&self.process.files).clone();
        let files = files.ok_or_else(|| Error::unavailable("no folder for saved I2C lists"))?;
        Ok(sw_i2c::Shelf::new(files.folders().i2c_lists()))
    }
}

/// The bus `bus` names.
#[cfg(not(target_arch = "wasm32"))]
fn bus(bus: &SourceRefOwned) -> Reply<sw_i2c::Bus> {
    sw_i2c::Bus::new(&bus.role.0, &bus.path).map_err(|sw_i2c::BadBus| CallError::Api(LibraryError::BadBus))
}

/// The library's error for `e`.
#[cfg(not(target_arch = "wasm32"))]
fn api(e: &sw_i2c::ShelfError) -> CallError<LibraryError> {
    CallError::Api(match e {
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

/// `all` as the answer of a list, which holds at most `N`.
fn listed<T, const N: usize>(all: Vec<T>) -> Reply<MaxLen<Vec<T>, N>> {
    MaxLen::new(all).map_err(|_| Error::internal(format!("the library has more than {N}")).into())
}

impl sw_library_api::Library for LibraryArea<'_> {
    async fn decoders(&self, cx: &CallContext) -> Reply<MaxLen<Vec<DecoderInfoOwned>, 256>> {
        listed(crate::decoders::list(self.process, self.process.session(cx)?.id)?)
    }

    async fn decoder(&self, cx: &CallContext, id: MaxLen<String, 64>) -> Reply<DecoderDetailOwned> {
        crate::decoders::detail(self.process, &*self.process.session(cx)?, &id).await
    }

    async fn regmaps(&self, cx: &CallContext) -> Reply<MaxLen<Vec<RegmapInfoOwned>, 256>> {
        listed(crate::regmaps::list(self.process, cx).await?)
    }

    async fn regmap(&self, cx: &CallContext, id: MaxLen<String, 64>, from: Option<MaxLen<String, 64>>) -> Reply<RegmapPageOwned> {
        crate::regmaps::page(self.process, cx, id.into_inner(), from.map(MaxLen::into_inner)).await
    }

    async fn boards(&self, cx: &CallContext) -> Reply<MaxLen<Vec<BoardInfoOwned>, BOARDS_MAX>> {
        listed(crate::boards::list(&*self.process.session(cx)?).await?)
    }

    async fn board(&self, cx: &CallContext, id: MaxLen<String, 64>) -> Reply<BoardDetailOwned> {
        crate::boards::detail(&*self.process.session(cx)?, id.into_inner()).await
    }

    async fn board_pins(
        &self,
        cx: &CallContext,
        id: MaxLen<String, 64>,
        part: MaxLen<String, 64>,
        from: Option<MaxLen<String, 64>>,
    ) -> Reply<BoardPinsPageOwned> {
        let from = from.map(MaxLen::into_inner);
        crate::boards::pins(&*self.process.session(cx)?, id.into_inner(), part.into_inner(), from).await
    }

    async fn chips_at(&self, _cx: &CallContext, address: u8) -> Reply<MaxLen<Vec<UsualChipOwned>, CHIPS_AT_MAX>> {
        listed(crate::regmaps::chips_at(address)?)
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
