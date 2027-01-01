//! The describers of every item type the app knows (AI-20): the [Describe](sw_describe::Describe) of each area's own
//! item types, the same for the timeline, for `capture.items` and for a program that reads a project.

use std::sync::Arc;
use sw_describe::Describers;
// each registers the describers of its items itself
use sw_camera as _;
use sw_gpio as _;
use sw_net as _;
use sw_portwright as _;
use sw_script as _;
use sw_waves as _;

/// The describers of the acts of the Who track, the transactions of a bus's I2C track, the chunks a UART received, the
/// bursts of a bursts track and those in groups, the frames a CAN bus received, those an SPI monitor saw and what
/// happened to a sound card's stream.
pub fn describers() -> Describers {
    let mut all = Describers::default();
    all.register(Arc::new(sw_session::ActDescriber));
    all.register(Arc::new(sw_i2c::CallDescriber));
    all.register(Arc::new(sw_uart::ChunkDescriber));
    all.register(Arc::new(sw_jobs::BurstDescriber));
    all.register(Arc::new(sw_jobs::GroupedBurstDescriber));
    all.register(Arc::new(sw_can::FrameDescriber));
    all.register(Arc::new(sw_logic::MarkDescriber));
    all.register(Arc::new(sw_spi::FrameDescriber));
    all.register(Arc::new(sw_spi::TransferDescriber));
    all.register(Arc::new(sw_spi::NoteDescriber));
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
    fn items_of_the_crates_that_register_themselves_are_told() {
        let all = super::describers();
        for (krate, path) in [
            ("ww_gpio", "IoPinEvent"),
            ("portwright_api", "VbusState"),
            ("sw_items", "wave::WaveLevels"),
        ] {
            assert!(all.of(krate, path).is_some(), "{krate}::{path} reads as text");
        }
    }

    #[test]
    fn a_burst_in_a_group_is_told() {
        let all = super::describers();
        assert!(
            all.of("sw_items", "burst_group::GroupedBurst").is_some(),
            "TL-388: its group and decay read as text"
        );
    }

    #[test]
    fn a_monitored_spi_frame_is_told() {
        let all = super::describers();
        assert!(all.of(sw_spi::FRAME_CRATE, sw_spi::FRAME_PATH).is_some(), "AI-20: a monitor's frames read as text");
    }
}
