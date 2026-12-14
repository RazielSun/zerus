//! Read a single regular file through the configured OpenSSH SFTP subsystem.
//! The v3 subset below checks size before OPEN, again on the handle and at
//! completion. There is no shell, directory traversal by glob or scp fallback.
//! A peer without the required metadata needs a manual download.
use super::*;
use std::io::Write;

const BLOCK: u32 = 64 * 1024;
const MAX_PACKET: usize = 256 * 1024;
const INVALID: &str = "Invalid SFTP preview response.";
const MANUAL: &str = "This file needs a manual download.";

fn invalid() -> io::Error {
    io::Error::other(INVALID)
}

fn number(input: &mut &[u8]) -> io::Result<u32> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn string(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

struct Sftp<R, W> {
    input: R,
    output: W,
    id: u32,
}

impl<R: Read, W: Write> Sftp<R, W> {
    fn request(&mut self, kind: u8, fields: &[u8], reply: u8) -> io::Result<Vec<u8>> {
        // INIT and VERSION carry the version in place of a request ID.
        self.id += 1;
        let id = if kind == 1 { 3 } else { self.id };
        self.output
            .write_all(&(5 + fields.len() as u32).to_be_bytes())?;
        self.output.write_all(&[kind])?;
        self.output.write_all(&id.to_be_bytes())?;
        self.output.write_all(fields)?;
        self.output.flush()?;
        let mut header = [0; 9];
        self.input.read_exact(&mut header)?;
        let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        if !(5..=MAX_PACKET).contains(&len) || header[4] != reply || header[5..] != id.to_be_bytes()
        {
            return Err(invalid());
        }
        let mut payload = vec![0; len - 5];
        self.input.read_exact(&mut payload)?;
        Ok(payload)
    }

    fn size(&mut self, kind: u8, target: &[u8], limit: u64) -> io::Result<u64> {
        let attrs = self.request(kind, target, 105)?; // ATTRS
        let mut attrs = attrs.as_slice();
        let flags = number(&mut attrs)?;
        if flags & 5 != 5 {
            return Err(invalid());
        } // require size and permissions
        let mut bytes = [0; 8];
        attrs.read_exact(&mut bytes)?;
        let bytes = u64::from_be_bytes(bytes);
        if flags & 2 != 0 {
            let _uid = number(&mut attrs)?;
            let _gid = number(&mut attrs)?;
        }
        let mode = number(&mut attrs)?;
        if mode & 0o170000 != 0o100000 || bytes == 0 || bytes > limit {
            return Err(io::Error::other(MANUAL));
        }
        Ok(bytes)
    }

    fn copy(&mut self, path: &str, limit: u64, mut out: impl Write) -> io::Result<()> {
        self.request(1, &[], 2)?;
        let path = if windows_absolute(path) {
            format!("/{}", path.replace('\\', "/"))
        } else {
            path.strip_prefix("~/").unwrap_or(path).to_owned()
        };
        let mut open = string(path.as_bytes());
        let bytes = self.size(17, &open, limit)?; // STAT
        open.extend_from_slice(&1u32.to_be_bytes()); // SSH_FXF_READ
        open.extend_from_slice(&0u32.to_be_bytes());
        let handle = self.request(3, &open, 102)?; // OPEN
        let mut raw = handle.as_slice();
        if number(&mut raw)? as usize != raw.len() || raw.len() > 256 {
            return Err(invalid());
        }
        if self.size(8, &handle, limit)? != bytes {
            return Err(invalid());
        } // FSTAT
        let mut offset = 0;
        while offset < bytes {
            let count = (bytes - offset).min(u64::from(BLOCK)) as u32;
            let mut read = handle.clone();
            read.extend_from_slice(&offset.to_be_bytes());
            read.extend_from_slice(&count.to_be_bytes());
            let data = self.request(5, &read, 103)?; // READ
            let mut chunk = data.as_slice();
            let received = number(&mut chunk)?;
            if received == 0 || received > count || received as usize != chunk.len() {
                return Err(invalid());
            }
            out.write_all(chunk)?;
            offset += u64::from(received);
        }
        if self.size(8, &handle, limit)? != bytes {
            return Err(invalid());
        }
        let status = self.request(4, &handle, 101)?; // CLOSE
        if number(&mut status.as_slice())? != 0 {
            return Err(invalid());
        }
        Ok(())
    }
}

pub(super) fn transfer(
    config: &Config,
    host: &str,
    path: &str,
    limit: u64,
    file: fs::File,
) -> Result<()> {
    let mut command = platform::ssh();
    command
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ConnectTimeout=8",
        ])
        .args(crate::machines::ssh_options(config, host))
        .args(["-s", host, "sftp"])
        .stderr(Stdio::null());
    platform::own_process_group(&mut command);
    let mut ssh = platform::spawn_ssh(&mut command, true, true, false)?;
    let mut stream = Sftp {
        input: ssh.stdout.take().unwrap(),
        output: ssh.stdin.take().unwrap(),
        id: 0,
    };
    let (send, receive) = mpsc::sync_channel(1);
    let path = path.to_owned();
    thread::spawn(move || {
        let result = stream.copy(&path, limit, file);
        drop(stream);
        let _ = send.send(result);
    });
    let result = receive.recv_timeout(Duration::from_secs(45));
    // The subsystem is scoped to this request. All data and the CLOSE
    // acknowledgement arrive before success. Never wait for a hung SSH exit.
    if !matches!(ssh.child.try_wait(), Ok(Some(_))) {
        platform::kill_process_group(&mut ssh.child);
        let _ = ssh.child.wait();
    }
    result.map_err(|_| Error::new(1, MANUAL))??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(kind: u8, id: u32, fields: &[u8]) -> Vec<u8> {
        [
            (5 + fields.len() as u32).to_be_bytes().as_slice(),
            &[kind],
            &id.to_be_bytes(),
            fields,
        ]
        .concat()
    }
    fn attrs(id: u32, bytes: u64) -> Vec<u8> {
        packet(
            105,
            id,
            &[
                &5u32.to_be_bytes()[..],
                &bytes.to_be_bytes(),
                &0o100600u32.to_be_bytes(),
            ]
            .concat(),
        )
    }
    #[test]
    fn size_gate_precedes_open_and_checks_the_same_handle() {
        for size in [4, 5] {
            let input = [
                packet(2, 3, &[]),
                attrs(2, size),
                packet(102, 3, &string(b"x")),
                attrs(4, 5),
            ]
            .concat();
            let mut s = Sftp {
                input: input.as_slice(),
                output: Vec::new(),
                id: 0,
            };
            assert!(s.copy("/x.mp4", 4, Vec::new()).is_err());
            assert_eq!(s.id, if size == 4 { 4 } else { 2 });
        }
    }
    #[test]
    fn bounded_preview_is_literal_and_refuses_growth_or_excess_data() {
        for (body, final_size, success) in
            [("test", 4, true), ("test", 5, false), ("extra", 4, false)]
        {
            let input = [
                packet(2, 3, &[]),
                attrs(2, 4),
                packet(102, 3, &string(b"x")),
                attrs(4, 4),
                packet(103, 5, &string(body.as_bytes())),
                attrs(6, final_size),
                packet(101, 7, &0u32.to_be_bytes()),
            ]
            .concat();
            let mut s = Sftp {
                input: input.as_slice(),
                output: Vec::new(),
                id: 0,
            };
            let mut out = Vec::new();
            assert_eq!(s.copy("~/x [a].png", 4, &mut out).is_ok(), success);
            assert!(s.output.windows(9).any(|s| s == b"x [a].png"));
            assert!(out.len() <= 4);
            if success {
                assert_eq!(out, b"test");
            }
        }
    }
}
