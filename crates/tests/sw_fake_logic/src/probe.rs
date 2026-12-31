//! [FakeProbe]: a fake device with a logic analyzer, its stream, two SPI buses and a clock.
//!
//! Their traits name no local form, so the fake answers its paths by hand, by the names in its own model.

use crate::{FakeAnalyzer, FakeSpi, FakeStream};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use tokio::time::Instant;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, no_item, not_done};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::shrink_wrap::UNib32;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, ApiItemOwned};
use ww_si::{Prefix, Second};

ww_codegen!(crate::probe::FakeProbeApi, bundle = "no_docs");

/// A probe.
#[ww_api_root]
pub trait FakeProbeApi {
    /// Its logic analyzer.
    ww_impl!(logic: ww_logic_analyzer::LogicAnalyzer);
    /// Its SPI buses.
    ww_impl!(spi[]: ww_spi::Spi);
    /// Its clock, which the times of a capture count on.
    ww_impl!(clock: ww_timebase::Clock);
    /// The stream of its logic analyzer.
    ww_impl!(streamer: ww_logic_analyzer::LogicStream);
}

/// How many SPI buses the probe has.
pub const SPI_BUSES: usize = 2;

/// What the fake holds.
#[derive(Debug, Default)]
struct State {
    analyzer: FakeAnalyzer,
    streamer: FakeStream,
    buses: [FakeSpi; SPI_BUSES],
    /// The time its clock told when it was set, and when that was; `None` for a clock that does not answer.
    clock: Mutex<Option<(Second, Instant)>>,
}

/// The state as [ProbeByPath] serves it.
struct Served(Arc<State>);

/// The probe by path.
struct ProbeByPath {
    served: Served,
    api: Arc<ApiBundleOwned>,
}

impl ProbeByPath {
    fn new(served: Served) -> Self {
        Self { served, api: api() }
    }

    fn with_api(self, api: Arc<ApiBundleOwned>) -> Self {
        Self { api, ..self }
    }

    fn answer(&self, path: &[u32], op: PathOp) -> Result<PathAnswer, Error> {
        let Some((first, rest)) = path.split_first() else {
            return Err(no_item(path));
        };
        let item = self.api.root.items.iter().find(|item| item.id.0 == *first).ok_or_else(|| no_item(path))?;
        let state = &self.served.0;
        match (item.ident.as_str(), rest) {
            ("logic", [id]) => state.analyzer.serve(self.name(item, *id, path)?, op, path),
            ("streamer", [id]) => state.streamer.serve(self.name(item, *id, path)?, op, path),
            ("spi", []) if matches!(op, PathOp::Read) => {
                let all = (0..).take(SPI_BUSES).map(UNib32).collect();
                encode(&ValidIndicesOwned::List(all)).map(PathAnswer::Bytes)
            }
            ("spi", [at, id]) => {
                let bus = usize::try_from(*at).ok().and_then(|at| state.buses.get(at)).ok_or_else(|| no_item(path))?;
                bus.serve(self.name(item, *id, path)?, op, path)
            }
            ("clock", [id]) if self.name(item, *id, path)? == "now" => {
                let set = *state.clock.lock().unwrap_or_else(PoisonError::into_inner);
                let (told, at) = set.ok_or_else(|| not_done(&op, path))?;
                let now = told.to_f64_in(Prefix::Nano) + at.elapsed().as_secs_f64() * 1e9;
                encode(&Second::nano(now.round() as u64)).map(PathAnswer::Bytes)
            }
            _ => Err(no_item(path)),
        }
    }

    /// The name of the item `id` of the trait at `item`.
    fn name<'a>(&'a self, item: &'a ApiItemOwned, id: u32, path: &[u32]) -> Result<&'a str, Error> {
        let level = item.get_as_level(&self.api).map_err(|_unknown| no_item(path))?;
        let found = level.items.iter().find(|item| item.id.0 == id);
        found.map(|item| item.ident.as_str()).ok_or_else(|| no_item(path))
    }
}

impl ByPath for ProbeByPath {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(self.api.clone())
    }

    fn request<'a>(&'a self, _cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(core::future::ready(self.answer(path, op)))
    }
}

/// A fake probe in memory that serves [FakeProbeApi] with its model, as a mount backend.
pub struct FakeProbe {
    by_path: ProbeByPath,
    state: Arc<State>,
}

crate::fake_device!(FakeProbe, ProbeByPath, Served, api);

impl FakeProbe {
    /// Its logic analyzer, `logic`.
    pub fn analyzer(&self) -> &FakeAnalyzer {
        &self.state.analyzer
    }

    /// The stream of its analyzer, `streamer`.
    pub fn streamer(&self) -> &FakeStream {
        &self.state.streamer
    }

    /// Its SPI buses, `spi[0]` first.
    pub fn buses(&self) -> &[FakeSpi; SPI_BUSES] {
        &self.state.buses
    }

    /// Its clock tells `now` and goes on from there with the time of the test; `None` for one that does not answer, as it is at the start.
    pub fn set_clock(&self, now: Option<Second>) {
        *self.state.clock.lock().unwrap_or_else(PoisonError::into_inner) = now.map(|now| (now, Instant::now()));
    }
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    crate::cached_api(&API, &FAKE_PROBE_API_BUNDLE)
}
