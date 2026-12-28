//! Original desktop helper admission for the Linux preview. Only the installed
//! desktop creates the stdin socket pair for its own direct child after a
//! native confirmation. No argument, environment marker or JSON grants this.
use super::Result;
use crate::platform;
use std::ffi::CStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub(super) struct Desktop {
    parent: platform::ProcessIdentity,
    image: platform::FileIdentity,
}

fn account() -> Result<PathBuf> {
    let mut buffer = vec![0u8; 65536];
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut found = std::ptr::null_mut();
    // SAFETY: NSS writes into these buffers. Copy the path before releasing
    // them, only on success and with an initialized, non-null result.
    unsafe {
        if libc::getpwuid_r(
            libc::geteuid(),
            entry.as_mut_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut found,
        ) != 0
            || found.is_null()
        {
            return Err("consent");
        }
        let dir = entry.assume_init().pw_dir;
        if dir.is_null() {
            return Err("consent");
        }
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(
            CStr::from_ptr(dir).to_bytes(),
        )))
    }
}

fn parent() -> Result<u32> {
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let mut cred = std::mem::MaybeUninit::<libc::ucred>::uninit();
    // SAFETY: exact native ucred storage and length. No caller-supplied PID.
    unsafe {
        if libc::getsockopt(
            0,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut len,
        ) != 0
            || len as usize != std::mem::size_of::<libc::ucred>()
        {
            return Err("consent");
        }
        let peer = cred.assume_init();
        if peer.pid <= 1 || peer.uid != libc::geteuid() || peer.pid != libc::getppid() {
            return Err("consent");
        }
        Ok(peer.pid as u32)
    }
}

impl Desktop {
    pub fn capture() -> Result<Self> {
        let pid = parent()?;
        let original = platform::process_identity(pid).ok_or("consent")?;
        let home = account()?;
        if !home.is_absolute() || platform::home_dir().as_ref() != Some(&home) {
            return Err("consent");
        }
        let executable = home.join(".local/bin/hgs-tray");
        let image = platform::file_identity(&executable).ok_or("consent")?;
        if platform::file_identity(Path::new(&format!("/proc/{pid}/exe"))) != Some(image)
            || platform::image_identity()
                != Some(platform::file_identity(&home.join(".local/bin/hgs")).ok_or("consent")?)
            || platform::process_identity(pid).as_ref() != Some(&original)
            || parent()? != pid
        {
            return Err("consent");
        }
        Ok(Self {
            parent: original,
            image,
        })
    }

    pub fn current(&self) -> Result<()> {
        if *self == Self::capture()? {
            Ok(())
        } else {
            Err("consent")
        }
    }
}
