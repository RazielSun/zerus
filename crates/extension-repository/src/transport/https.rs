//! The native operator configuration supplies the address and trust roots.
//! The TLS name is never resolved or passed through a URL parser.
use super::{Error, Result, MAX_METADATA};
use rustls::{pki_types::ServerName, ClientConfig, ClientConnection, RootCertStore};
use std::net::IpAddr;
use std::sync::Arc;

pub(crate) struct Mirror {
    pub host: String,
    pub ip: IpAddr,
    pub port: u16,
    pub ca_der: Option<Vec<u8>>,
}

impl Mirror {
    pub(crate) fn validate(&self) -> Result<()> {
        self.server_name()?;
        if self.ca_der.is_some() {
            self.roots()?;
        }
        Ok(())
    }

    fn server_name(&self) -> Result<ServerName<'static>> {
        let unicast = match self.ip {
            IpAddr::V4(ip) => (1..224).contains(&ip.octets()[0]),
            IpAddr::V6(ip) => {
                !ip.is_unspecified() && !ip.is_multicast() && ip.to_ipv4_mapped().is_none()
            }
        };
        if !unicast
            || self.port == 0
            || self.host.len() > 253
            || self.host.split('.').any(|label| {
                !(1..=63).contains(&label.len())
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
        {
            return Err(Error::Unavailable);
        }
        match ServerName::try_from(self.host.clone()) {
            Ok(name @ ServerName::DnsName(_)) => Ok(name),
            _ => Err(Error::Unavailable),
        }
    }

    fn roots(&self) -> Result<RootCertStore> {
        let mut roots = RootCertStore::empty();
        if let Some(ca) = &self.ca_der {
            if ca.len() > MAX_METADATA {
                return Err(Error::Limits);
            }
            roots
                .add(ca.as_slice().into())
                .map_err(|_| Error::Unavailable)?;
        } else {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
        Ok(roots)
    }
}

pub(super) struct Tls {
    config: Arc<ClientConfig>,
    name: ServerName<'static>,
}

impl Tls {
    pub(super) fn new(mirror: &Mirror) -> Result<Self> {
        let name = mirror.server_name()?;
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| Error::Unavailable)?
                .with_root_certificates(mirror.roots()?)
                .with_no_client_auth();
        Ok(Self {
            config: Arc::new(config),
            name,
        })
    }

    pub(super) fn connection(&self) -> Result<ClientConnection> {
        ClientConnection::new(self.config.clone(), self.name.clone())
            .map_err(|_| Error::Unavailable)
    }
}
