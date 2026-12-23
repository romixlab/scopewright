//! How the items of each type the app knows are told as text (AI-20): the [Describe](sw_describe::Describe) of each
//! area's own item types, the same for the timeline and for `capture.items`.

use std::sync::Arc;
use sw_describe::Describers;

/// The describers of the acts of the Who track, the transactions of a bus's I2C track, the chunks a UART received, the
/// bursts of a bursts track, the frames a CAN bus received, those an SPI monitor saw and what
/// happened to a sound card's stream.
pub(crate) fn describers() -> Describers {
    let mut all = Describers::default();
    all.register(Arc::new(sw_session::ActDescriber));
    all.register(Arc::new(sw_i2c::CallDescriber));
    all.register(Arc::new(sw_uart::ChunkDescriber));
    all.register(Arc::new(sw_jobs::BurstDescriber));
    all.register(Arc::new(sw_can::FrameDescriber));
    all.register(Arc::new(sw_spi::FrameDescriber));
    all.register_linked();
    // a sound card records natively only, as `sw_sound` is a dependency there
    #[cfg(not(target_arch = "wasm32"))]
    all.register(Arc::new(sw_sound::EventDescriber));
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_type_says_what_its_lane_holds() {
        for told in super::describers().iter() {
            let holds = told.holds().unwrap_or_else(|| panic!("{:?} says nothing", told.kind()));
            assert!(!holds.text.is_empty() && holds.hover.ends_with('.'), "{holds:?}");
        }
    }

    #[test]
    fn a_received_can_frame_is_told() {
        let all = super::describers();
        assert!(all.of(sw_can::FRAME_CRATE, sw_can::FRAME_PATH).is_some(), "CAN-2: a bus's frames read as text");
    }

    #[test]
    fn a_monitored_spi_frame_is_told() {
        let all = super::describers();
        assert!(all.of(sw_spi::FRAME_CRATE, sw_spi::FRAME_PATH).is_some(), "AI-20: a monitor's frames read as text");
    }
}
