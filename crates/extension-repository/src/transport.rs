//! Each refresh uses one fixed local test server or one HTTPS mirror.
//! No DNS, environment proxy settings, URL resolution, redirects or retries.
mod https;
mod socket;
use crate::{Error, Result};
pub(crate) use https::Mirror;
use https::Tls;
use socket::Socket;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const MAX_HEADERS: usize = 8192;
const MAX_REQUESTS: u8 = 32;
const MAX_BYTES: usize = 2 << 20;
// Includes raw TLS handshakes, headers, control traffic and outgoing requests.
const MAX_WIRE: usize = 4 << 20;
pub(crate) const MAX_METADATA: usize = 32 << 10;
const TIMEOUT: Duration = Duration::from_secs(1);

pub(crate) struct Session {
    endpoint: SocketAddr,
    authority: String,
    namespace: String,
    tls: Option<Tls>,
    wire: usize,
    deadline: Instant,
    remaining: usize,
    requests: u8,
}

fn left(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|t| !t.is_zero())
        .ok_or(Error::Unavailable)
}

pub(crate) fn valid_namespace(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !matches!(
            name,
            "studio" | "zerus" | "root" | "timestamp" | "snapshot" | "targets"
        )
}

// The transport only admits metadata and digest-addressed catalogs for
// the selected namespace. All other paths are refused before connecting.
fn allowed(namespace: &str, path: &str) -> bool {
    if path == "/metadata/timestamp.json" {
        return true;
    }
    if let Some((version, role)) = path
        .strip_prefix("/metadata/")
        .and_then(|s| s.split_once('.'))
    {
        return (matches!(role, "root.json" | "snapshot.json" | "targets.json")
            || role.strip_suffix(".json") == Some(namespace))
            && version.len() <= 10
            && !version.starts_with('0')
            && version.bytes().all(|b| b.is_ascii_digit())
            && version.parse::<u32>().is_ok();
    }
    path.strip_prefix("/targets/")
        .and_then(|s| s.strip_prefix(namespace))
        .and_then(|s| s.strip_prefix('/'))
        .and_then(|s| s.strip_suffix(".catalog.json"))
        .is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

impl Session {
    pub(crate) fn new(port: u16) -> Result<Self> {
        if port < 1024 {
            return Err(Error::Unavailable);
        }
        let endpoint = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        Ok(Self {
            endpoint,
            authority: endpoint.to_string(),
            namespace: "orbit".to_owned(),
            tls: None,
            wire: MAX_WIRE,
            deadline: Instant::now() + Duration::from_secs(10),
            remaining: MAX_BYTES,
            requests: MAX_REQUESTS,
        })
    }

    pub(crate) fn https(mirror: &Mirror, namespace: &str) -> Result<Self> {
        if !valid_namespace(namespace) {
            return Err(Error::Delegation);
        }
        let tls = Tls::new(mirror)?;
        let authority = if mirror.port == 443 {
            mirror.host.clone()
        } else {
            format!("{}:{}", mirror.host, mirror.port)
        };
        Ok(Self {
            endpoint: SocketAddr::new(mirror.ip, mirror.port),
            authority,
            namespace: namespace.to_owned(),
            tls: Some(tls),
            wire: MAX_WIRE,
            deadline: Instant::now() + Duration::from_secs(30),
            remaining: MAX_BYTES,
            requests: MAX_REQUESTS,
        })
    }

    pub(crate) fn get(&mut self, path: &str, limit: usize) -> Result<Option<Vec<u8>>> {
        if !allowed(&self.namespace, path) {
            return Err(Error::Metadata);
        }
        self.requests = self.requests.checked_sub(1).ok_or(Error::Limits)?;
        if self.wire == 0 {
            return Err(Error::Limits);
        }
        let timeout = if self.tls.is_some() {
            Duration::from_secs(10)
        } else {
            TIMEOUT
        };
        let deadline = self.deadline.min(Instant::now() + timeout);
        let mut socket = Socket {
            socket: TcpStream::connect_timeout(&self.endpoint, left(deadline)?)
                .map_err(|_| Error::Unavailable)?,
            deadline,
            budget: &mut self.wire,
        };
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.authority
        );
        let answer = match &self.tls {
            Some(tls) => {
                let mut connection = tls.connection()?;
                let mut stream = rustls::Stream::new(&mut connection, &mut socket);
                exchange(&mut stream, &request, limit, &mut self.remaining)
            }
            None => exchange(&mut socket, &request, limit, &mut self.remaining),
        };
        left(deadline)?;
        if answer.is_err() && self.wire == 0 {
            return Err(Error::Limits);
        }
        answer
    }
}

fn exchange(
    stream: &mut (impl Read + Write),
    request: &str,
    limit: usize,
    remaining: &mut usize,
) -> Result<Option<Vec<u8>>> {
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|_| Error::Unavailable)?;
    let mut buf = [0; MAX_HEADERS];
    let mut size = 0;
    let (start, length) = loop {
        if size == buf.len() {
            return Err(Error::Limits);
        }
        let n = stream
            .read(&mut buf[size..])
            .map_err(|_| Error::Unavailable)?;
        if n == 0 {
            return Err(Error::Download);
        }
        size += n;
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut response = httparse::Response::new(&mut headers);
        if let httparse::Status::Complete(start) =
            response.parse(&buf[..size]).map_err(|_| Error::Download)?
        {
            match response.code {
                Some(404) => return Ok(None),
                Some(200) => (),
                _ => return Err(Error::Download),
            }
            let mut length = None;
            for h in response.headers {
                if h.name.eq_ignore_ascii_case("transfer-encoding")
                    || h.name.eq_ignore_ascii_case("content-encoding")
                {
                    return Err(Error::Download);
                }
                if h.name.eq_ignore_ascii_case("content-length") {
                    if length.is_some() || !h.value.iter().all(u8::is_ascii_digit) {
                        return Err(Error::Download);
                    }
                    length = std::str::from_utf8(h.value)
                        .ok()
                        .and_then(|v| v.parse::<usize>().ok());
                    if length.is_none() {
                        return Err(Error::Download);
                    }
                }
            }
            break (start, length.ok_or(Error::Download)?);
        }
    };
    if length == 0 || size - start > length {
        return Err(Error::Download);
    }
    if length > limit || length > *remaining {
        return Err(Error::Limits);
    }
    *remaining -= length;
    let mut result = vec![0; length];
    let mut offset = size - start;
    result[..offset].copy_from_slice(&buf[start..size]);
    while offset < length {
        let n = stream
            .read(&mut result[offset..])
            .map_err(|_| Error::Unavailable)?;
        if n == 0 {
            return Err(Error::Download);
        }
        offset += n;
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests;
