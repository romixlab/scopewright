//! USB Power Delivery of the plug: what it offers, the contract in force and the messages that led to it (PWR-4).

mod describe;
mod log;

pub use describe::{MESSAGE_RESET, MESSAGE_TROUBLE, MESSAGE_USUAL, MessageDescriber};
pub use log::{Entry, Message, PdLog};

use portwright_api::{CcPolarity, MeterReading, PdContract, PdSource, PdState};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::units::Item;
use ww_si::{Ampere, Count, Millis};

/// Shortest time between two changes of the source's state.
const CHANGES_MIN: Millis<u32> = Millis::new(50);
/// The shortest and the longest time between two readings of the current.
const READING_TIMES: (Millis<u32>, Millis<u32>) = (Millis::new(100), Millis::new(500));

/// What the plug's PD source last said.
#[derive(Debug, Clone, Default)]
pub struct Pd {
    /// Off, or what it offers.
    pub source: Option<PdSource>,
    /// Where the negotiation stands.
    pub state: Option<PdState>,
    /// Voltage and current now.
    pub reading: Option<MeterReading>,
    /// The messages since the device came.
    pub log: PdLog,
}

impl Model for Pd {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .follow("plug.pd", &["source", "state"], CHANGES_MIN)
            .follow_beating("meter", &["reading"], READING_TIMES)
            .open("pd_log"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "plug.pd.source" => self.source = Some(value.read()?),
            "plug.pd.state" => self.state = Some(value.read()?),
            "meter.reading" => self.reading = Some(value.read()?),
            "pd_log" => self.log.push(value.read()?),
            _ => {}
        }
        Ok(())
    }

    fn missed(&mut self, name: &str, items: Count<Item, u64>) {
        if name == "pd_log" {
            self.log.lost(items);
        }
    }
}

impl Pd {
    /// The CC line the device is on, while there is one.
    pub fn cc(&self) -> Option<CcPolarity> {
        match self.state.as_ref()? {
            PdState::Attached { cc } | PdState::Contract { cc, .. } | PdState::NoPd { cc } | PdState::Failed { cc } => Some(*cc),
            _ => None,
        }
    }

    /// The contract in force.
    pub fn contract(&self) -> Option<&PdContract> {
        match self.state.as_ref()? {
            PdState::Contract { contract, .. } => Some(contract),
            _ => None,
        }
    }

    /// The current the device draws, once it is supplied: with a contract, or as a device without PD.
    pub fn drawn(&self) -> Option<Ampere> {
        match self.state.as_ref()? {
            PdState::Contract { .. } | PdState::NoPd { .. } => self.reading.as_ref().map(|reading| reading.current),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::Volt;

    fn told(state: &PdState) -> Pd {
        let mut pd = Pd::default();
        let reading = MeterReading { vbus_in: Volt::base(5.0_f32), current: Ampere::base(0.4_f32) };
        pd.take(&Value::of("meter.reading", None, &reading).expect("a reading")).expect("a reading");
        pd.take(&Value::of("plug.pd.state", None, state).expect("a state")).expect("a state");
        pd
    }

    #[test]
    fn a_contract_says_what_was_taken_and_what_is_drawn() {
        let contract = PdContract {
            object_position: 1,
            voltage: Volt::base(5.0_f32),
            operating_current: Ampere::milli(500_u32),
            max_current: Ampere::milli(3_000_u32),
        };
        let pd = told(&PdState::Contract { cc: CcPolarity::Cc2, contract: contract.clone() });
        assert_eq!(pd.contract(), Some(&contract));
        assert_eq!(pd.cc(), Some(CcPolarity::Cc2));
        assert_eq!(pd.drawn(), Some(Ampere::base(0.4_f32)));
    }

    #[test]
    fn nothing_is_drawn_before_a_device_is_supplied() {
        let waiting = told(&PdState::Unattached);
        assert_eq!(waiting.cc(), None);
        assert_eq!(waiting.drawn(), None);
        let found = told(&PdState::Attached { cc: CcPolarity::Cc1 });
        assert_eq!(found.cc(), Some(CcPolarity::Cc1));
        assert_eq!(found.drawn(), None);
    }

    #[test]
    fn only_lost_messages_show_in_the_log() {
        let mut pd = Pd::default();
        pd.missed("swo", Count::new(2));
        assert!(pd.log.is_empty());
        pd.missed("pd_log", Count::new(2));
        assert_eq!(pd.log.entries().next(), Some(&Entry::Lost(Count::new(2))));
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of("meter.reading", None, &7_u8).expect("a byte");
        assert!(Pd::default().take(&wrong).is_err());
    }
}
