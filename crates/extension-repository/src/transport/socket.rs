//! Set the remaining deadline on each actual syscall. A single rustls
//! read or handshake can otherwise consume many socket timeouts.
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub(super) struct Socket<'a> {
    pub socket: TcpStream,
    pub deadline: Instant,
    pub budget: &'a mut usize,
}

impl Socket<'_> {
    fn left(&self) -> io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if *self.budget == 0 {
            return Err(io::Error::other("repository traffic limit"));
        }
        Ok(left)
    }
}

impl Read for Socket<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.left()?))?;
        let max = buf.len().min(*self.budget);
        let count = self.socket.read(&mut buf[..max])?;
        *self.budget -= count;
        Ok(count)
    }
}

impl Write for Socket<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.left()?))?;
        let count = self.socket.write(&buf[..buf.len().min(*self.budget)])?;
        *self.budget -= count;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}
