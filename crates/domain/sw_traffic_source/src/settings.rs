//! What can be set of a capture.

use eventfull_pipeline::Group;
use shrink_wrap::prelude::*;
use sw_os_traffic::{Ask, BUFFER_MAX, FilterError, Options, SNAP_MAX, Source, Times, filter};
use ww_si::Bytes;

/// Bytes of a MiB.
const MIB: u32 = 1 << 20;

/// Which traffic is taken, and how.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq))]
pub struct TrafficSettingsOwned {
    /// The network cards by name, such as `eth0`, and USB buses, such as `usb:1`. `usb:0` is all buses.
    /// With `reach:all` beside them, cards give the packets for other PCs too (promiscuous), as far as they reach the card.
    pub sources: Vec<String>,
    /// How many bytes of a packet are kept, 1 to 262,144.
    pub kept: u32,
    /// The memory in which the kernel holds packets, in MiB for each source, 1 to 256.
    pub buffer: u32,
    /// Which packets are taken, such as `tcp port 443 and not host 10.0.0.1`. Empty for all.
    pub filter: String,
    /// Takes the times from the card, where the system has turned them on, not from the kernel.
    pub card_times: bool,
}

/// The settings of a source of traffic.
pub type TrafficSettings = TrafficSettingsOwned;

impl Default for TrafficSettingsOwned {
    fn default() -> Self {
        let Options { snap, buffer, .. } = Options::default();
        Self {
            sources: Vec::new(),
            kept: snap.get(),
            buffer: buffer.get().div_ceil(MIB),
            filter: String::new(),
            card_times: false,
        }
    }
}

impl Group for TrafficSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-capture.traffic";
    const LABEL: &'static str = "Live traffic";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::settings::TrafficSettingsOwned);

    fn check(&self) -> Result<(), (&'static str, String)> {
        self.sources_of().map_err(|why| ("sources", why))?;
        self.options().map(drop)
    }
}

impl TrafficSettingsOwned {
    /// The sources.
    ///
    /// # Errors
    ///
    /// Why they cannot be captured, as a sentence.
    fn sources_of(&self) -> Result<Vec<Source>, String> {
        let sources = Ask::of_values(&self.sources).map_err(|error| error.to_string())?.sources;
        let has_bus = sources.iter().any(|source| matches!(source, Source::Usb(_)));
        if has_bus && !self.filter.trim().is_empty() {
            return Err("A USB bus takes no filter. Capture it without network cards, or clear the filter.".to_owned());
        }
        Ok(sources)
    }

    /// Whether it names nothing to capture.
    pub(crate) fn is_without_source(&self) -> bool {
        self.sources_of().is_ok_and(|sources| sources.is_empty())
    }

    /// What the opener is told beside the sources.
    ///
    /// # Errors
    ///
    /// The setting that cannot be used, and why.
    pub(crate) fn options(&self) -> Result<Options, (&'static str, String)> {
        let within = |size: Option<u32>, max: Bytes<u32>| size.map(Bytes::new).filter(|size| size.get() > 0 && *size <= max);
        let snap = within(Some(self.kept), SNAP_MAX);
        let buffer = within(self.buffer.checked_mul(MIB), BUFFER_MAX);
        let told = |error: FilterError| ("filter", format!("The filter does not work: {error}."));
        Ok(Options {
            snap: snap.ok_or_else(|| ("kept", format!("It must be 1 to {} bytes.", SNAP_MAX.get())))?,
            buffer: buffer.ok_or_else(|| ("buffer", format!("It must be 1 to {} MiB.", BUFFER_MAX.get() / MIB)))?,
            filter: filter(&self.filter).map_err(told)?,
            times: if self.card_times { Times::Card } else { Times::Kernel },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::TrafficSettings;
    use eventfull_pipeline::Group as _;
    use sw_os_traffic::{Options, Times};

    /// The field that is wrong in `settings`.
    fn wrong(settings: &TrafficSettings) -> Option<&'static str> {
        settings.check().err().map(|(field, _)| field)
    }

    #[test]
    fn as_they_begin_they_ask_for_what_a_capture_is_without_settings() {
        let settings = TrafficSettings::default();
        assert_eq!(settings.options(), Ok(Options::default()));
        assert_eq!(wrong(&settings), None);
    }

    #[test]
    fn they_become_options() {
        let settings = TrafficSettings {
            kept: 96,
            buffer: 1,
            card_times: true,
            ..TrafficSettings::default()
        };
        let options = settings.options().expect("they are good");
        assert_eq!(options.times, Times::Card);
        assert_eq!((options.snap.get(), options.buffer.get()), (96, 1 << 20));
    }

    #[test]
    fn each_wrong_one_is_named() {
        let good = TrafficSettings {
            sources: vec!["eth0".into(), "usb:1".into(), "reach:all".into()],
            ..TrafficSettings::default()
        };
        assert_eq!(wrong(&good), None);
        assert_eq!(wrong(&TrafficSettings { filter: "tcp".into(), ..good.clone() }), Some("sources"));
        assert_eq!(wrong(&TrafficSettings { sources: vec!["eth0".into(); 2], ..good.clone() }), Some("sources"));
        assert_eq!(wrong(&TrafficSettings { sources: vec!["../x".into()], ..good.clone() }), Some("sources"));
        assert_eq!(wrong(&TrafficSettings { kept: 0, ..good.clone() }), Some("kept"));
        assert_eq!(wrong(&TrafficSettings { buffer: u32::MAX, ..good.clone() }), Some("buffer"));
        let filtered = TrafficSettings { sources: vec!["eth0".into()], filter: "tcp and".into(), ..good };
        assert_eq!(wrong(&filtered), Some("filter"));
    }
}
