//! The state of the bus and its bit rate, read only: the panel changes neither (CAN-5).

use crate::request::Bus;
use egui::{Context, Ui};
use futures_lite::{Stream, StreamExt as _, stream};
use sw_api::Caller;
use sw_panels::{Api, window_time};
use sw_tree::device::{self, Target};
use ve_basics::calls::im_promise::Follow;
use ve_theme::{Tip, Tokens, Tone, UiExt as _};
use wire_weaver::by_path::PathOp;
use wire_weaver::observe::{ObserveMode, ObserveProperty, Observed};
use ww_api::prelude::DeserializeShrinkWrapOwned;
use ww_can_bus::{CanConfig, CapabilitiesOwned, ErrorState, Mode, Status, Timing};
use ww_si::exact_units::Exact;
use ww_si::prefix::One;
use ww_si::units::{Baud, BitPerSecond};
use ww_si::{Fixed, Hertz, Micros, Millis, Overflow, Prefix, Rounding};

/// A bit rate in whole bits a second.
type Rate = Fixed<Baud, One, u32>;
/// From this rate on it is told in Mbit/s.
const MEGABIT: Rate = Fixed::new(1_000_000);

/// How long after the state stopped coming it is asked for again.
const AGAIN: Millis<u64> = Millis::new(5_000);
/// Most states taken in a frame of the window; only the last one shows.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 64;

/// How a bus runs, as its device tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Running {
    mode: Mode,
    /// The bit rate; `None` when the device's answer gives none.
    nominal: Option<Rate>,
    /// The bit rate of the data of a CAN FD frame; `None` without CAN FD.
    data: Option<Rate>,
}

/// Asks how the bus of `target` runs, by the paths of its `config` and its `capabilities`.
pub(crate) async fn running(
    api: &Caller,
    target: &Target,
    config: Option<Vec<u32>>,
    capabilities: Option<Vec<u32>>,
) -> Result<Running, String> {
    let config: CanConfig = told(api, target, config).await?;
    let data = config.fd.map(|fd| fd.data);
    let is_counted = |timing: &Timing| timing.segments().is_some();
    // segments are counted in periods of the controller's clock
    let clock = if is_counted(&config.nominal) || data.as_ref().is_some_and(is_counted) {
        Some(told::<CapabilitiesOwned>(api, target, capabilities).await?.clock)
    } else {
        None
    };
    Ok(Running {
        mode: config.mode,
        nominal: rate(&config.nominal, clock),
        data: data.and_then(|data| rate(&data, clock)),
    })
}

/// The answer of the method at `path`, which takes no arguments.
async fn told<T: DeserializeShrinkWrapOwned>(api: &Caller, target: &Target, path: Option<Vec<u32>>) -> Result<T, String> {
    let path = path.ok_or("the device leaves that out")?;
    let answer = device::request(api.clone(), target.clone(), path, PathOp::Call(Vec::new())).await;
    let bytes = answer.map_err(|error| error.to_string())?.into_bytes().map_err(|error| error.to_string())?;
    T::from_ww_bytes_owned(&bytes).map_err(|error| format!("the answer does not read: {error}"))
}

fn rate(timing: &Timing, clock: Option<Hertz>) -> Option<Rate> {
    match timing {
        Timing::Rate { rate, .. } => rate.to_in::<u32>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked).map(Fixed::new),
        _ => timing.segments()?.bit_rate(clock?),
    }
}

/// `rate` in words: "500 kbit/s".
fn rate_text(rate: Rate) -> String {
    let prefix = if rate >= MEGABIT { Prefix::Mega } else { Prefix::Kilo };
    // on a CAN bus a symbol is a bit
    Exact::<BitPerSecond>::int(rate.get().into()).in_prefix(prefix).to_string()
}

const fn mode_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Off => "off",
        Mode::Config => "being configured",
        Mode::Normal => "sends and receives",
        Mode::Restricted => "receives and acknowledges only",
        Mode::ListenOnly => "listens only",
        Mode::InternalLoopback => "loops back inside",
        Mode::ExternalLoopback => "loops back on the bus",
        Mode::Test => "in a pin test",
        Mode::Sleep => "asleep",
        Mode::Unknown(_) => "in a mode this version does not know",
    }
}

/// The name of `state`, how it is told and what it means.
const fn state_text(state: ErrorState) -> (&'static str, Tone, &'static str) {
    match state {
        ErrorState::Stopped => ("Stopped", Tone::Off, "The controller is off the bus, or was not configured yet"),
        ErrorState::Active => ("Active", Tone::Good, "The bus works: both error counters are below 96"),
        ErrorState::Warning => ("Warning", Tone::Warn, "An error counter is at 96 or above"),
        ErrorState::Passive => ("Passive", Tone::Warn, "An error counter is above 127: the controller no longer stops bad frames"),
        ErrorState::BusOff => ("Bus off", Tone::Crit, "Too many sends failed: the controller left the bus until it recovers"),
        ErrorState::Sleeping => ("Asleep", Tone::Off, "The controller sleeps until something wakes it"),
        ErrorState::Unknown(_) => ("Unknown", Tone::Neutral, "This version does not know the state"),
    }
}

/// What following the state gives: the state, or why it does not come.
type Told = Result<Known, String>;

/// A state, and whether the device tells its next change.
#[derive(Debug, Clone, PartialEq)]
struct Known {
    status: Status,
    is_followed: bool,
}

impl Known {
    fn of(value: &[u8], is_followed: bool) -> Told {
        let status = Status::from_ww_bytes_owned(value).map_err(|error| format!("the state does not read: {error}"))?;
        Ok(Self { status, is_followed })
    }
}

/// Follows the property at `path` of `target`: its value now, then each change. Of a device that tells no
/// changes it gives the value now, and ends.
fn follow(api: Caller, target: Target, mut path: Vec<u32>) -> impl Stream<Item = Told> + Send + use<> {
    let index = path.pop();
    let observed = async move {
        let index = index.ok_or_else(|| Told::Err("the device's root is no state".to_owned()))?;
        let mode = ObserveMode::OnChange { min: Micros::new(0) };
        let observed = device::observe(api.clone(), target.clone(), path.clone(), vec![ObserveProperty { index, mode }]).await;
        let why = match observed {
            Ok(answer) => match answer.refused.first() {
                Some(refused) => format!("the device refuses: {:?}", refused.reason),
                None => return Ok(answer.updates),
            },
            Err(error) => error.to_string(),
        };
        path.push(index);
        let read = device::request(api, target, path, PathOp::Read).await;
        let read = read
            .map_err(|error| error.to_string())
            .and_then(|read| read.into_bytes().map_err(|error| error.to_string()));
        Err(read.map_err(|error| format!("{why}; {error}")).and_then(|value| Known::of(&value, false)))
    };
    stream::once_future(observed).flat_map(|answer| match answer {
        Ok(updates) => updates
            .filter_map(|update| match update {
                Ok(Observed::Value { value, .. }) => Some(Known::of(&value, true)),
                Err(error) => Some(Err(error.to_string())),
                // a state missed on the way is followed by the next one
                Ok(_) => None,
            })
            .boxed(),
        Err(read) => stream::once(read).boxed(),
    })
}

/// The line that says how the bus is.
#[derive(Default)]
pub(crate) struct StatusLine {
    follow: Option<Follow<Told>>,
    now: Option<Told>,
    /// The state is asked for again then, on the window's clock.
    again: Option<Millis<u64>>,
}

impl StatusLine {
    /// Ends following the state: the bus is another one, or gone.
    pub(crate) fn close(&mut self) {
        *self = Self::default();
    }

    /// Takes what came of the state of `bus`. True when the controller changed its state, and with
    /// it maybe its bit rate.
    pub(crate) fn logic(&mut self, ctx: &Context, api: &Api, bus: &Bus) -> bool {
        let Some(path) = &bus.status else { return false };
        let was = self.state();
        let Some(follow) = &mut self.follow else {
            self.open(ctx, api, (&bus.target, path.as_slice()));
            return false;
        };
        let last = follow.take(ITEMS_PER_FRAME_MAX).pop();
        if follow.has_items() {
            ctx.request_repaint();
        } else if let Some(end) = follow.ended() {
            self.follow = None;
            self.again = Some(window_time(ctx).saturating_add(AGAIN));
            ctx.request_repaint_after(AGAIN.into());
            // a state that was read holds until it is read again, an error tells more than the end
            if matches!(last.as_ref().or(self.now.as_ref()), None | Some(Ok(Known { is_followed: true, .. }))) {
                self.now = Some(Err(end.to_string()));
                return false;
            }
        }
        if let Some(last) = last {
            self.now = Some(last);
        }
        let now = self.state();
        was.is_some() && now.is_some() && was != now
    }

    fn open(&mut self, ctx: &Context, api: &Api, (target, path): (&Target, &[u32])) {
        if let Some(again) = self.again {
            let left = again.saturating_sub(window_time(ctx));
            if left > Millis::new(0) {
                return ctx.request_repaint_after(left.into());
            }
        }
        let (caller, target, path) = (sw_panels::caller(api), target.clone(), path.to_vec());
        let open = move || follow(caller.clone(), target.clone(), path.clone());
        self.follow = Some(Follow::spawn(api.runtime(), "can.status", open));
    }

    fn state(&self) -> Option<ErrorState> {
        self.now.as_ref()?.as_ref().ok().map(|known| known.status.state)
    }

    /// Draws the state, the error counters and the bit rate of `bus`.
    pub(crate) fn ui(&self, ui: &mut Ui, bus: &Bus) {
        ui.horizontal_wrapped(|ui| {
            match &self.now {
                Some(Ok(known)) => state(ui, &known.status),
                Some(Err(why)) => {
                    let label = ui.muted_label("The device does not tell the bus's state");
                    Tip::new("State").text(why.as_str()).show(label);
                }
                None if bus.status.is_none() => drop(ui.muted_label("The device has no state of the bus")),
                None => drop(ui.muted_label("Reading the bus's state…")),
            }
            match &bus.running {
                Ok(running) => bit_rate(ui, running),
                Err(why) => {
                    let label = ui.muted_label("The device does not tell its bit rate");
                    Tip::new("Bit rate").text(why.as_str()).show(label);
                }
            }
        });
    }
}

fn state(ui: &mut Ui, status: &Status) {
    let (name, tone, about) = state_text(status.state);
    let color = tone.ink(&Tokens::of_ui(ui));
    Tip::new("State of the bus").text(about).show(ui.colored_label(color, name));
    let counters = ui.label(format!("errors: sending {}, receiving {}", status.tec, status.rec));
    Tip::new("Error counters")
        .text(
            "The controller's error counters: 8 more for an error in a frame it sends, 1 less for a frame that went well. Above 127 \
             it is passive, above 255 it leaves the bus",
        )
        .show(counters);
}

fn bit_rate(ui: &mut Ui, running: &Running) {
    let nominal = running.nominal.map_or_else(|| "bit rate unknown".to_owned(), rate_text);
    let text = match running.data {
        Some(data) => format!("{nominal}, data {}", rate_text(data)),
        None => nominal,
    };
    let about = "The bit rate the device runs at, and that of the data of a CAN FD frame. This panel does not change it: the \
                 device's API view does";
    Tip::new("Bit rate").text(about).show(ui.label(text));
    Tip::new("Mode")
        .text("What the controller does on the bus")
        .show(ui.muted_label(mode_text(running.mode)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_can_bus::BitTiming;

    #[test]
    fn a_bit_rate_is_told_from_segments_or_as_it_was_asked_for() {
        // 80 MHz by 10 is 8 MHz, and a bit has 16 quanta
        let segments = Timing::Segments(BitTiming {
            prescaler: Fixed::new(10),
            seg1: Fixed::new(13),
            seg2: Fixed::new(2),
            sjw: Fixed::new(1),
        });
        let told = |clock| rate(&segments, clock).map(rate_text);
        assert_eq!(told(Some(Hertz::base(80_000_000_u32))).as_deref(), Some("500 kbit/s"));
        assert_eq!(told(None), None, "without the clock nobody knows");
        assert_eq!(rate_text(Fixed::new(2_000_000)), "2 Mbit/s");
        assert_eq!(rate_text(Fixed::new(83_333)), "83.333 kbit/s");
        assert_eq!(rate_text(Fixed::new(1_000_000)), "1 Mbit/s");
        assert_eq!(rate_text(Fixed::new(999_999)), "999.999 kbit/s");
        assert_eq!(rate_text(Fixed::new(500)), "0.5 kbit/s");
        assert_eq!(rate_text(Fixed::new(0)), "0 kbit/s");
    }
}
