//! Only one writer talks to App Server. TUI traffic and accepted voice turns
//! are serialized here. The private control socket cannot carry arbitrary RPCs.
use super::*;
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdin};
use tungstenite::{Message, WebSocket};

fn readable(fd: i32) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}
fn poll(fds: &mut [libc::pollfd], ms: i32) -> Result<()> {
    // SAFETY: the array remains exclusively borrowed for the synchronous poll.
    if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, ms) } < 0 {
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(err(e));
        }
    }
    Ok(())
}
fn peer(stream: &UnixStream) -> Option<u32> {
    #[cfg(target_os = "linux")]
    let (level, key, mut cred) = (
        libc::SOL_SOCKET,
        libc::SO_PEERCRED,
        libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        },
    );
    #[cfg(target_os = "macos")]
    let (level, key, mut cred) = (libc::SOL_LOCAL, libc::LOCAL_PEERPID, 0 as libc::pid_t);
    let mut size = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SAFETY: getsockopt receives the platform's credential buffer and its exact length.
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            level,
            key,
            std::ptr::addr_of_mut!(cred).cast(),
            &mut size,
        )
    } != 0
        || size as usize != std::mem::size_of_val(&cred)
    {
        return None;
    }
    #[cfg(target_os = "linux")]
    let cred = cred.pid;
    u32::try_from(cred).ok()
}
fn connect(
    listener: UnixListener,
    tui: &mut Child,
    server: &mut Child,
) -> Result<WebSocket<UnixStream>> {
    let start = Instant::now();
    loop {
        let mut fds = [readable(listener.as_raw_fd())];
        poll(&mut fds, 150)?;
        if tui.try_wait().map_err(err)?.is_some()
            || server.try_wait().map_err(err)?.is_some()
            || start.elapsed() > Duration::from_secs(30)
        {
            return Err("Codex voice terminal startup failed".into());
        }
        if fds[0].revents == 0 {
            continue;
        }
        let (s, _) = listener.accept().map_err(err)?;
        if peer(&s) != Some(tui.id()) {
            continue;
        }
        s.set_read_timeout(Some(Duration::from_secs(4)))
            .map_err(err)?;
        s.set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(err)?;
        let socket = tungstenite::accept(s).map_err(|_| "Codex TUI handshake failed")?;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(2)))
            .map_err(err)?;
        return Ok(socket);
    }
}
#[derive(Default)]
struct Channel {
    protocol: protocol::Protocol,
    pending: Option<Offer>,
}
impl Channel {
    fn server(&mut self, raw: &str) -> Result<bool> {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return Err("Malformed Codex server response".into());
        };
        self.protocol.observe_server(&value);
        let mut internal = false;
        if let Some(offer) = &mut self.pending {
            internal = value["id"] == offer.rpc && value.get("method").is_none();
            if offer.observe(&value) {
                if let Some(offer) = self.pending.take() {
                    // An unavailable journal leaves the durable offer uncertain.
                    // It must not tear down the person's terminal or replay.
                    let _ = offer.finish();
                }
            }
        }
        Ok(!internal)
    }
    fn control(
        &mut self,
        target: &mut Value,
        mut client: UnixStream,
        writer: &mut ChildStdin,
    ) -> Result<()> {
        client
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(err)?;
        client
            .set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(err)?;
        let mut command = String::new();
        if BufReader::new((&client).take(48))
            .read_line(&mut command)
            .is_err()
        {
            return Ok(());
        }
        let id = command.trim_end();
        let route = self.protocol.qualified_model().map(|model| {
            let account = target["account_id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("native-codex");
            json!({"direct":target["codex_voice"]["generation"],"model":model,"account":account})
        });
        let reply = if let Some(route) = route.filter(rejection::direct_route) {
            if id == "profile" {
                json!({"thread":self.protocol.thread,"route":route,"first_prompt":self.protocol.first_prompt()})
            } else if uuid(&json!(id)) && self.pending.is_none() && self.protocol.ready() {
                target["conversation_id"] = json!(self.protocol.thread);
                if let Ok(Some(offer)) = Offer::reserve(target, &route, id, self.protocol.first_prompt()) {
                    let request = offer.request();
                    self.pending = Some(offer);
                    self.protocol.offered();
                    writeln!(writer, "{request}").map_err(err)?;
                }
                json!("checked")
            } else {
                json!("busy")
            }
        } else {
            json!("changed")
        };
        let _ = writeln!(client, "{reply}");
        Ok(())
    }
}

pub(super) fn serve(
    listener: UnixListener,
    control: UnixListener,
    spawned: &mut supervisor::Spawned,
    tui: &mut Child,
) -> Result<()> {
    let child = &mut spawned.child;
    let mut ws = connect(listener, tui, child)?;
    let writer = child.stdin.as_mut().ok_or("Missing Codex pipe")?;
    let reader = child.stdout.as_mut().ok_or("Missing Codex pipe")?;
    let mut channel = Channel::default();
    let mut buf = [0u8; 65536];
    let mut lines = Vec::new();
    let mut target = spawned.record.clone();
    loop {
        let mut fds = [
            readable(reader.as_raw_fd()),
            readable(ws.get_ref().as_raw_fd()),
            readable(control.as_raw_fd()),
        ];
        poll(&mut fds, 500)?;
        if fds[0].revents != 0 {
            let n = reader.read(&mut buf).map_err(err)?;
            if n == 0 {
                return Err("Codex App Server stopped".into());
            }
            lines.extend_from_slice(&buf[..n]);
            if lines.len() > 64 * 1024 * 1024 {
                return Err("Codex server frame too large".into());
            }
            if let Some(end) = lines.iter().rposition(|b| *b == b'\n') {
                for line in lines[..end]
                    .split(|b| *b == b'\n')
                    .filter(|l| !l.is_empty())
                {
                    let text = std::str::from_utf8(line).map_err(err)?;
                    if channel.server(text)? {
                        ws.send(Message::text(text)).map_err(err)?;
                    }
                }
                lines.drain(..=end);
            }
        }
        if fds[1].revents != 0 {
            loop {
                match ws.read() {
                    Ok(Message::Text(text)) => {
                        let v: Value = serde_json::from_str(&text).map_err(err)?;
                        channel.protocol.observe_client(&v);
                        writeln!(writer, "{text}").map_err(err)?;
                    }
                    Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => {
                        return Ok(())
                    }
                    Ok(Message::Ping(_)) => ws.flush().map_err(err)?,
                    Ok(Message::Pong(_)) => (),
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        break
                    }
                    _ => return Err("Codex terminal disconnected".into()),
                }
            }
        }
        if channel
            .pending
            .as_ref()
            .is_some_and(|p| p.started.elapsed() > Duration::from_secs(30))
        {
            channel.pending = None;
        }
        // Drain all terminal traffic and native state events before admitting
        // a competing direct request. No server writer exists outside this loop.
        if fds[2].revents != 0 && fds[0].revents == 0 && fds[1].revents == 0 && lines.is_empty() {
            let (client, _) = control.accept().map_err(err)?;
            channel.control(&mut target, client, writer)?;
        }
        if tui.try_wait().map_err(err)?.is_some() {
            return Ok(());
        }
    }
}
