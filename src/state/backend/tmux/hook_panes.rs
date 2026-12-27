//! Overlap client startup with a contended hook writer. The client
//! waits for stdin. Only the guard holder can issue the pane query.
use super::{pane_rows, PaneRow, PANE_FORMAT};
use crate::state::{storage, string};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use zerus_client_core::unix_spawn;

const MAX_REPLY: u64 = 4096;

pub(in crate::state) struct HookPanes {
    child: Child,
    output: UnixStream,
    socket: String,
    server: u32,
    identity: (u64, u64),
}

fn socket_id(path: &str) -> Option<(u64, u64)> {
    let m = std::fs::symlink_metadata(path).ok()?;
    m.file_type().is_socket().then(|| (m.dev(), m.ino()))
}

impl HookPanes {
    pub(in crate::state) fn start() -> Option<Self> {
        if crate::state::effort::picker_entered() {
            return None;
        }
        #[cfg(test)]
        if super::super::FAKE.with(std::cell::Cell::get).is_some() {
            return None;
        }
        let tmux = std::env::var("TMUX").ok()?;
        let (endpoint, _) = tmux.rsplit_once(',')?;
        let (socket, pid) = endpoint.rsplit_once(',')?;
        let server = pid.parse::<u32>().ok()?;
        if server == 0 || !Path::new(socket).is_absolute() || socket.contains(['\n', '\r', '\t']) {
            return None;
        }
        let identity = socket_id(socket)?;
        // Keep even a legacy client interpreting '-' as a filename away
        // from project files. Do not change relative PATH resolution.
        if std::env::split_paths(&std::env::var_os("PATH")?).any(|p| !p.is_absolute())
            || !matches!(std::fs::symlink_metadata("/-"), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return None;
        }
        let turn = unix_spawn::try_turn().ok()?;
        let (output, writer) = unix_spawn::socket_pair_in_turn(&turn).ok()?;
        output.set_nonblocking(true).ok()?;
        // Never start a server. An unsupported client, an unexpected
        // diagnostic on either stream or a changed socket takes the
        // ordinary locked list-panes path.
        let mut command = Command::new("tmux");
        command
            .current_dir("/")
            .args(["-N", "source-file", "-"])
            .stdin(Stdio::piped())
            .stderr(OwnedFd::from(writer.try_clone().ok()?))
            .stdout(OwnedFd::from(writer));
        let child = unix_spawn::spawn_in_turn(&turn, &mut command).ok()?;
        Some(Self {
            child,
            output,
            socket: socket.into(),
            server,
            identity,
        })
    }

    pub(in crate::state) fn query(
        mut self,
        _guard: &storage::Guard,
        record: &Value,
    ) -> Option<Vec<PaneRow>> {
        let pane = string(record, "pane")
            .strip_prefix('%')?
            .parse::<u32>()
            .ok()?;
        let name = storage::terminal_name(record);
        if !super::can_target_session(name) || socket_id(&self.socket)? != self.identity {
            return None;
        }
        // Only a decimal pane number and a fresh hex nonce enter tmux
        // syntax. Never interpolate a label, path, run or hook input.
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let request = format!(
            "list-panes -s -t '%{pane}' -F '{nonce}\t#{{pid}}\t#{{socket_path}}\t{PANE_FORMAT}'\n"
        );
        self.child
            .stdin
            .take()?
            .write_all(request.as_bytes())
            .ok()?;
        let deadline = Instant::now() + Duration::from_millis(100);
        loop {
            if let Some(status) = self.child.try_wait().ok()? {
                if !status.success() {
                    return None;
                }
                break;
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_micros(250));
        }
        // A single short reply fits in the socket buffer. Require EOF
        // even when a PATH wrapper keeps a copy of the output descriptor.
        let mut bytes = Vec::new();
        (&self.output)
            .take(MAX_REPLY + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_REPLY || socket_id(&self.socket)? != self.identity {
            return None;
        }
        let prefix = format!("{nonce}\t{}\t{}\t", self.server, self.socket);
        let row = std::str::from_utf8(&bytes)
            .ok()?
            .strip_prefix(&prefix)?
            .strip_suffix('\n')?;
        if row.contains(['\n', '\r']) || row.matches('\t').count() != 4 {
            return None;
        }
        let rows = pane_rows(row.as_bytes());
        let [one] = rows.as_slice() else { return None };
        (one.session == name && one.pane == string(record, "pane")).then_some(rows)
    }
}

impl Drop for HookPanes {
    fn drop(&mut self) {
        // This is only the private -N client. Never signal the server.
        self.child.stdin.take();
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
