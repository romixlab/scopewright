//! The endpoints the links run over, each made for one link alone.
//!
//! An endpoint is announced nowhere: who has the link has its key, and the relay or the addresses to reach it at.

use crate::link::{ADDRESSES_MAX, RELAY_MAX};
use core::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use core::time::Duration;
use sw_settings::ShareRelay;
use ww_iroh::iroh::endpoint::presets;
use ww_iroh::iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode, RelayUrl, SecretKey};

/// How long a relay may take to answer a new link before the link does without one.
const RELAY_WAIT: Duration = Duration::from_secs(10);
/// How long the addresses of this PC may take to be found.
const ADDRESSES_WAIT: Duration = Duration::from_secs(3);
/// How often they are looked at meanwhile.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// What goes wrong with an endpoint.
pub(crate) type GroundError = Box<dyn std::error::Error + Send + Sync>;

/// Where endpoints listen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ground {
    /// On every network of this PC.
    Net,
    /// On its loopback alone, without a relay, whatever is set.
    #[cfg(feature = "test-support")]
    Loopback,
}

/// The endpoint of a share, with how it is reached.
pub(crate) struct Place {
    pub(crate) endpoint: Endpoint,
    /// The relay it is met at; `None` where there is none or it does not answer.
    pub(crate) relay: Option<String>,
    /// Where it is reached without one; empty with a relay, as the addresses of a home are nobody's who only has the link.
    pub(crate) addresses: Vec<SocketAddr>,
    /// The port it listens at.
    pub(crate) port: Option<u16>,
}

impl Ground {
    /// The endpoint of a share with `key`, met at `relay` and listening at `port` where that is free.
    pub(crate) async fn share(self, key: SecretKey, relay: &ShareRelay, port: Option<u16>) -> Result<Place, GroundError> {
        let mode = self.mode(relay)?;
        let has_relay = !matches!(mode, RelayMode::Disabled);
        let endpoint = match self.bind(key.clone(), mode.clone(), port).await {
            Err(_taken) if port.is_some() => self.bind(key, mode, None).await?,
            bound => bound?,
        };
        let port = endpoint.bound_sockets().iter().find(|at| at.is_ipv4()).map(SocketAddr::port);
        if has_relay && tokio::time::timeout(RELAY_WAIT, endpoint.online()).await.is_ok() {
            let relay = endpoint
                .addr()
                .relay_urls()
                .next()
                .map(ToString::to_string)
                .filter(|relay| relay.len() <= RELAY_MAX);
            if relay.is_some() {
                return Ok(Place { endpoint, relay, addresses: Vec::new(), port });
            }
        }
        let addresses = self.addresses(&endpoint).await;
        if addresses.is_empty() {
            endpoint.close().await;
            return Err("this PC is in no network".into());
        }
        Ok(Place { endpoint, relay: None, addresses, port })
    }

    /// The endpoint of a guest, which meets the other PC at `relay` alone.
    pub(crate) async fn guest(self, relay: Option<&str>) -> Result<Endpoint, GroundError> {
        let relay = relay.map_or(ShareRelay::Off, |relay| ShareRelay::Url(relay.to_owned()));
        self.bind(SecretKey::generate(), self.mode(&relay)?, None).await
    }

    fn mode(self, relay: &ShareRelay) -> Result<RelayMode, GroundError> {
        match self {
            Self::Net => {}
            #[cfg(feature = "test-support")]
            Self::Loopback => return Ok(RelayMode::Disabled),
        }
        Ok(match relay {
            ShareRelay::Public => RelayMode::Default,
            ShareRelay::Off => RelayMode::Disabled,
            ShareRelay::Url(url) => RelayMode::Custom(RelayMap::from(url.parse::<RelayUrl>()?)),
        })
    }

    async fn bind(self, key: SecretKey, mode: RelayMode, port: Option<u16>) -> Result<Endpoint, GroundError> {
        let port = port.unwrap_or(0);
        let builder = || {
            Endpoint::builder(presets::Minimal)
                .relay_mode(mode.clone())
                .secret_key(key.clone())
                .clear_ip_transports()
        };
        let builder = match self {
            Self::Net => {
                let v4 = || builder().bind_addr((Ipv4Addr::UNSPECIFIED, port));
                // a PC without IPv6 shares over IPv4 alone
                match v4()?.bind_addr((Ipv6Addr::UNSPECIFIED, 0))?.bind().await {
                    Ok(endpoint) => return Ok(endpoint),
                    Err(_no_v6) => v4()?,
                }
            }
            #[cfg(feature = "test-support")]
            Self::Loopback => builder().bind_addr((Ipv4Addr::LOCALHOST, port))?,
        };
        Ok(builder.bind().await?)
    }

    /// Where `endpoint` is reached in the networks of this PC, at most [ADDRESSES_MAX].
    async fn addresses(self, endpoint: &Endpoint) -> Vec<SocketAddr> {
        let look = || -> Vec<SocketAddr> {
            match self {
                Self::Net => endpoint.addr().ip_addrs().copied().take(ADDRESSES_MAX).collect(),
                #[cfg(feature = "test-support")]
                Self::Loopback => endpoint.bound_sockets(),
            }
        };
        let found = async {
            loop {
                let addresses = look();
                if !addresses.is_empty() {
                    return addresses;
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
        };
        tokio::time::timeout(ADDRESSES_WAIT, found).await.unwrap_or_default()
    }
}

/// The address `link` names, as an endpoint dials it.
pub(crate) fn address(link: &crate::link::Link) -> Result<EndpointAddr, GroundError> {
    let mut address = EndpointAddr::new(ww_iroh::iroh::PublicKey::from_bytes(&link.key)?);
    if let Some(relay) = &link.relay {
        address = address.with_relay_url(relay.parse::<RelayUrl>()?);
    }
    Ok(link.addresses.iter().copied().fold(address, EndpointAddr::with_ip_addr))
}
