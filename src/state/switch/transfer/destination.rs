//! Destination operations stay below the originally opened directory.
use super::*;
use crate::state::repositories::directory::Directory;
use std::fs::File;

pub(super) struct Destination {
    anchor: Directory,
    selected: PathBuf,
    missing: Vec<String>,
}
impl std::fmt::Debug for Destination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Destination")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}
impl Destination {
    /// Read-only preflight pins the deepest existing ancestor. Missing child
    /// directories are created only after the explicit Switch reaches copying.
    pub(super) fn pin(parent: &Path) -> Result<Self> {
        let mut selected = parent.to_path_buf();
        let mut missing = Vec::new();
        loop {
            match std::fs::symlink_metadata(&selected) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let leaf = selected
                        .file_name()
                        .and_then(|s| s.to_str())
                        .ok_or("Invalid conversation directory")?
                        .to_owned();
                    missing.push(leaf);
                    if !selected.pop() {
                        return Err("Missing conversation directory ancestor".into());
                    }
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        missing.reverse();
        let path = crate::platform::canonical(&selected).map_err(|e| e.to_string())?;
        let anchor = Directory::open(&path)?;
        let pinned = Self {
            anchor,
            selected,
            missing,
        };
        pinned.verify()?;
        Ok(pinned)
    }
    pub(super) fn verify(&self) -> Result<()> {
        self.anchor.verify()?;
        let current = crate::platform::canonical(&self.selected).map_err(|e| e.to_string())?;
        if Directory::open(&current)?.object()? != self.anchor.object()? {
            return Err("The conversation destination directory changed".into());
        }
        Ok(())
    }
    pub(super) fn open(&self) -> Result<Vec<Directory>> {
        self.verify()?;
        let mut held = vec![Directory::open(&self.anchor.path)?];
        for name in &self.missing {
            // This name was absent at admission. Never adopt a directory
            // that arrived while the original session was being paused.
            let next = held
                .last()
                .unwrap()
                .create(name, &format!(".zerus-dir-{}", uuid::Uuid::new_v4()))?;
            held.push(next);
        }
        self.verify()?;
        for directory in &held {
            directory.verify()?;
        }
        Ok(held)
    }
}

pub(super) fn open(directory: &Directory, name: &str, create: bool) -> Result<File> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
        return Err("Invalid conversation filename".into());
    }
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        let name = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
        let flags = if create {
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL
        } else {
            libc::O_RDONLY
        };
        // SAFETY: one checked component relative to the retained parent.
        let fd = unsafe {
            libc::openat(
                directory.descriptor(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    #[cfg(windows)]
    {
        // Directory retains every ancestor without write/delete sharing on
        // Windows, so this path cannot be redirected while it is held.
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(create).create_new(create);
        crate::platform::no_follow(&mut options)
            .open(directory.path.join(name))
            .map_err(|e| e.to_string())
    }
}

pub(super) fn exists(directory: &Directory, name: &str) -> Result<bool> {
    #[cfg(unix)]
    {
        let name = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe {
            libc::fstatat(
                directory.descriptor(),
                name.as_ptr(),
                &mut metadata,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } == 0
        {
            return Ok(true);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(false)
        } else {
            Err(e.to_string())
        }
    }
    #[cfg(windows)]
    {
        match std::fs::symlink_metadata(directory.path.join(name)) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub(super) struct Staging<'a> {
    directory: &'a Directory,
    name: String,
    pub file: File,
    pending: std::cell::Cell<bool>,
}
impl<'a> Staging<'a> {
    pub(super) fn create(directory: &'a Directory) -> Result<Self> {
        let name = format!(".zerus-conversation-{}.tmp", uuid::Uuid::new_v4());
        let file = open(directory, &name, true)?;
        Ok(Self {
            directory,
            name,
            file,
            pending: std::cell::Cell::new(true),
        })
    }
    pub(super) fn publish(&self, name: &str) -> Result<()> {
        #[cfg(unix)]
        {
            let from = std::ffi::CString::new(self.name.as_str()).map_err(|e| e.to_string())?;
            let to = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
            // linkat is an atomic no-replace publication on the same volume.
            // Both names are relative to the original directory, even if its
            // former pathname was moved after the last verification.
            if unsafe {
                libc::linkat(
                    self.directory.descriptor(),
                    from.as_ptr(),
                    self.directory.descriptor(),
                    to.as_ptr(),
                    0,
                )
            } != 0
            {
                return Err(format!(
                    "Cannot publish conversation without replacement: {}",
                    std::io::Error::last_os_error()
                ));
            }
            self.unlink();
            if unsafe { libc::fsync(self.directory.descriptor()) } != 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        #[cfg(windows)]
        {
            // Ancestor sharing pins the path. Hard-link publication never
            // replaces; a filesystem without that primitive safely refuses.
            std::fs::hard_link(
                self.directory.path.join(&self.name),
                self.directory.path.join(name),
            )
            .map_err(|e| e.to_string())?;
            self.unlink();
        }
        Ok(())
    }
    fn unlink(&self) {
        if !self.pending.replace(false) {
            return;
        }
        #[cfg(unix)]
        {
            let name = std::ffi::CString::new(self.name.as_str()).expect("generated name");
            // Only our unpredictable staging name, in the held original parent.
            unsafe { libc::unlinkat(self.directory.descriptor(), name.as_ptr(), 0) };
        }
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(self.directory.path.join(&self.name));
        }
    }
}
impl Drop for Staging<'_> {
    fn drop(&mut self) {
        self.unlink();
    }
}
