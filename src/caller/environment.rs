//! Bounded local process evidence shared by caller checks. No session or provider lookup.
/// The three session markers, each as it begins an environment entry.
pub(crate) const MARKERS: [&[u8]; 3] = [b"HGS_SESSION=", b"HGS_RUN_ID=", b"HGS_SESSION_ID="];

/// One process's environment, bounded. The agent a caller descends from runs
/// as this user, so only this user's processes are read.
#[cfg(target_os = "linux")]
pub(crate) fn environment(pid: u32) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(format!("/proc/{pid}/environ"))?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 1 << 20 {
        return Err(std::io::Error::other("environment is too large"));
    }
    Ok(bytes)
}

/// This process's own environment, from the process itself. The walk takes
/// the caller's markers from here and never from the system's read of the
/// caller, which macOS may withhold for a signed release build of `hgs`.
pub(crate) fn own_environment() -> Vec<u8> {
    let mut bytes = Vec::new();
    for (key, value) in std::env::vars_os() {
        bytes.extend_from_slice(key.as_encoded_bytes());
        bytes.push(b'=');
        bytes.extend_from_slice(value.as_encoded_bytes());
        bytes.push(0);
    }
    bytes
}

/// What the macOS read passes to `KERN_PROCARGS2`, as the Linux read's bound.
#[cfg(any(target_os = "macos", test))]
pub(crate) const PROCARGS_BUFFER: usize = 1 << 20;

/// The same read on macOS, through `KERN_PROCARGS2`.
#[cfg(target_os = "macos")]
pub(crate) fn environment(pid: u32) -> std::io::Result<Vec<u8>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as i32];
    let mut bytes = vec![0u8; PROCARGS_BUFFER];
    let mut size = bytes.len();
    // SAFETY: the buffer and the size are valid for the call.
    let code = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if code != 0 {
        return Err(std::io::Error::other("environment is unavailable"));
    }
    bytes.truncate(size);
    procargs_environment(&bytes, PROCARGS_BUFFER)
}

/// The environment part of a `KERN_PROCARGS2` answer, which holds the
/// argument count, the executable and its padding, the arguments and then
/// the environment, read into a buffer of `capacity` bytes.
///
/// macOS withholds the environment of some programs from a reader of the
/// same user by ending the answer right after the arguments, without an
/// error. A process whose environment is really empty still leaves the
/// kernel's own `key=value` strings there. So a tail with no byte other than
/// NUL is a withheld read, never an empty environment. Three other shapes are
/// unreadable: an answer that fills the buffer, which may be cut; fewer
/// arguments than the count; and an argument that begins with a marker name,
/// which means the count has run into the environment (an empty first
/// argument, or arguments the process rewrote with fewer separators).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn procargs_environment(bytes: &[u8], capacity: usize) -> std::io::Result<Vec<u8>> {
    let invalid = || std::io::Error::other("environment is unavailable");
    if bytes.len() >= capacity {
        return Err(invalid());
    }
    let count = bytes.get(..4).ok_or_else(invalid)?;
    let argc = i32::from_ne_bytes(count.try_into().map_err(|_| invalid())?);
    if !(1..=4096).contains(&argc) {
        return Err(invalid());
    }
    let after = |rest: &[u8]| -> std::io::Result<usize> {
        Ok(rest
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(invalid)?
            + 1)
    };
    let mut rest = &bytes[4..];
    rest = &rest[after(rest)?..];
    while rest.first() == Some(&0) {
        rest = &rest[1..];
    }
    for _ in 0..argc {
        let end = after(rest)?;
        if MARKERS.iter().any(|prefix| rest[..end].starts_with(prefix)) {
            return Err(invalid());
        }
        rest = &rest[end..];
    }
    if rest.iter().all(|byte| *byte == 0) {
        return Err(withheld());
    }
    Ok(rest.to_vec())
}

/// The system answered for a process but left its environment out.
#[derive(Debug)]
struct Withheld;

impl std::fmt::Display for Withheld {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the system withholds this process's environment")
    }
}

impl std::error::Error for Withheld {}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn withheld() -> std::io::Error {
    std::io::Error::other(Withheld)
}

pub(crate) fn is_withheld(error: &std::io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Withheld>())
}

/// Unsupported platforms refuse before this read is reachable. This fallback
/// stays an error; it can never establish an unmarked person's authority.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn environment(_pid: u32) -> std::io::Result<Vec<u8>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "this computer does not expose another process's environment",
    ))
}
