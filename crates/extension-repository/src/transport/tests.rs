use super::*;
use std::net::TcpListener;

const PATH: &str = "/metadata/timestamp.json";

fn exchange(response: &str, limit: usize, budget: usize) -> Result<Option<Vec<u8>>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let endpoint = listener.local_addr().unwrap();
    let mut session = Session::new(endpoint.port()).unwrap();
    session.remaining = budget;
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            client.set_read_timeout(Some(TIMEOUT)).unwrap();
            let request =
                format!("GET {PATH} HTTP/1.1\r\nHost: {endpoint}\r\nConnection: close\r\n\r\n");
            let mut received = vec![0; request.len()];
            client.read_exact(&mut received).unwrap();
            assert_eq!(received, request.as_bytes());
            client.write_all(response.as_bytes()).unwrap();
        });
        session.get(PATH, limit)
    })
}

#[test]
fn accepts_only_fixed_paths_and_unprivileged_loopback_ports() {
    assert!(matches!(Session::new(1023), Err(Error::Unavailable)));
    for role in ["root", "targets", "snapshot", "orbit"] {
        assert!(allowed("orbit", &format!("/metadata/10.{role}.json")));
    }
    assert!(allowed(
        "orbit",
        &format!("/targets/orbit/{}.catalog.json", "ab".repeat(32))
    ));
    for path in [
        "http://example.org",
        "/metadata/01.orbit.json",
        "/metadata/.root.json",
        "/metadata/1.custom.json",
        "/metadata/1.root.json\r\nX: bad",
        "/metadata/timestamp.json?extra",
        "/metadata/../targets.json",
        "/targets/orbit/catalog.json",
    ] {
        assert!(!allowed("orbit", path));
    }
}

#[test]
fn bounded_http_has_no_redirects_transforms_or_ambiguous_lengths() {
    let ok = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(exchange(ok, 2, 2), Ok(Some(b"{}".to_vec())));
    assert_eq!(exchange("HTTP/1.1 404 Missing\r\n\r\n", 2, 2), Ok(None));
    assert_eq!(exchange(ok, 1, 2), Err(Error::Limits));
    assert_eq!(exchange(ok, 2, 1), Err(Error::Limits));
    for reply in [
        "302 Found\r\nLocation: https://example.org/\r\nContent-Length: 2",
        "200 OK\r\nContent-Length: 2\r\nContent-length: 2",
        "200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked",
        "200 OK\r\nContent-Length: 2\r\nContent-Encoding: gzip",
        "200 OK\r\nContent-Length: +2",
        "200 OK",
        "200 OK\r\nContent-Length: 3",
    ] {
        assert_eq!(
            exchange(&format!("HTTP/1.1 {reply}\r\n\r\n{{}}"), 8, 8),
            Err(Error::Download)
        );
    }
}

#[test]
fn exhausted_budgets_are_checked_before_connect() {
    let mut session = Session::new(1024).unwrap();
    session.deadline = Instant::now();
    assert_eq!(session.get(PATH, 1), Err(Error::Unavailable));
    session.requests = 0;
    assert_eq!(session.get(PATH, 1), Err(Error::Limits));
}

fn mirror(port: u16) -> Mirror {
    Mirror {
        host: "mirror.example.org".into(),
        ip: Ipv4Addr::LOCALHOST.into(),
        port,
        ca_der: None,
    }
}

#[test]
fn https_separates_the_dns_identity_from_the_numeric_connection() {
    let mut m = mirror(443);
    m.validate().unwrap();
    let session = Session::https(&m, "kiln").unwrap();
    assert_eq!(session.authority, "mirror.example.org");
    assert_eq!(session.endpoint, "127.0.0.1:443".parse().unwrap());
    assert!(session.tls.is_some());
    m.port = 8443;
    m.ip = "::1".parse().unwrap();
    let session = Session::https(&m, "kiln").unwrap();
    assert_eq!(session.authority, "mirror.example.org:8443");
    assert_eq!(session.endpoint, "[::1]:8443".parse().unwrap());
    assert!(session.tls.is_some());
    m.port = 0;
    assert!(m.validate().is_err());
    m.port = 443;
    for ip in [
        "0.0.0.0",
        "224.1.2.3",
        "255.255.255.255",
        "::",
        "ff02::1",
        "::ffff:0.0.0.0",
    ] {
        m.ip = ip.parse().unwrap();
        assert!(m.validate().is_err());
    }
}

#[test]
fn unusable_names_or_roots_are_refused_before_any_connection() {
    for host in [
        "",
        "https://mirror.example.org",
        "user@example.com",
        "mirror.example.org:443",
        "127.0.0.1",
        "[::1]",
        "host\r\nX: bad",
        "mirror.example.org/upload",
        "mirror.example.org.",
        "mirror..org",
        "-bad.example.org",
        "bad-.example.org",
        "bad_name.example.org",
        "UPPER.example.org",
        "é.example.org",
        "*.example.org",
        &format!("{}.example.org", "a".repeat(64)),
        &format!("{}.org", "a.".repeat(130)),
    ] {
        let config = Mirror {
            host: host.into(),
            ..mirror(443)
        };
        assert!(config.validate().is_err(), "{host:?}");
        assert!(Session::https(&config, "kiln").is_err());
    }
    let mut config = mirror(443);
    for invalid in [vec![], vec![0x1f; 256], vec![0; MAX_METADATA + 1]] {
        config.ca_der = Some(invalid);
        assert!(config.validate().is_err());
        assert!(Session::https(&config, "kiln").is_err());
    }
}

#[test]
fn https_paths_stay_under_the_exact_delegated_namespace() {
    let config = mirror(443);
    for invalid in [
        "studio",
        "zerus",
        "root",
        "timestamp",
        "snapshot",
        "targets",
        "",
        "a/b",
        "0a",
        "kiln.",
        "kiln-",
        "KILN",
        &"k".repeat(41),
    ] {
        assert!(matches!(
            Session::https(&config, invalid),
            Err(Error::Delegation)
        ));
    }
    let ns = "kiln-2";
    let mut session = Session::https(&config, ns).unwrap();
    let digest = "bc".repeat(32);
    assert!(allowed(ns, "/metadata/12.kiln-2.json"));
    assert!(allowed(
        ns,
        &format!("/targets/kiln-2/{digest}.catalog.json")
    ));
    for path in [
        "/metadata/12.orbit.json",
        "/metadata/12.kiln.json",
        "/metadata/1.kiln-2/sub.json",
        &format!("/targets/orbit/{digest}.catalog.json"),
        &format!("/targets/kiln-2-other/{digest}.catalog.json"),
        &format!("/targets/kiln-2/{digest}.catalog.json?token=value"),
    ] {
        assert_eq!(session.get(path, 8), Err(Error::Metadata));
    }
    assert_eq!(session.requests, MAX_REQUESTS);
    assert_eq!(session.wire, MAX_WIRE);
}

#[test]
fn the_wire_budget_already_applies_to_the_tls_handshake() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut session =
        Session::https(&mirror(listener.local_addr().unwrap().port()), "kiln").unwrap();
    session.wire = 1;
    assert_eq!(session.get(PATH, MAX_METADATA), Err(Error::Limits));
    assert_eq!(session.wire, 0);
    assert_eq!(session.remaining, MAX_BYTES);
    listener.set_nonblocking(true).unwrap();
    let (mut client, _) = listener.accept().unwrap();
    client.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut bytes = vec![];
    client.read_to_end(&mut bytes).unwrap();
    // Only the TLS record type fits. No fallback to a plaintext request.
    assert_eq!(bytes, [0x16]);
    assert_eq!(session.get(PATH, MAX_METADATA), Err(Error::Limits));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn socket_checks_time_and_traffic_on_every_read_and_write() {
    // The TLS layer may do several underlying reads for one record.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.write_all(b"abc").unwrap();
    let mut budget = 2;
    let mut stream = Socket {
        socket,
        deadline: Instant::now(),
        budget: &mut budget,
    };
    let mut bytes = [0; 3];
    assert_eq!(
        stream.read(&mut bytes).unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
    assert_eq!(
        stream.write(b"x").unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
    stream.deadline = Instant::now() + TIMEOUT;
    stream.write_all(b"x").unwrap();
    assert_eq!(stream.read(&mut bytes).unwrap(), 1);
    assert_eq!(bytes[0], b'a');
    assert!(stream.read(&mut bytes).is_err());
    assert!(stream.write(b"x").is_err());
    assert_eq!(budget, 0);
}
