//! A hook publishes a single replacement under the state writer. On local
//! APFS, order its data before the rename and drain both phases together.
//! See macOS fcntl(2), F_BARRIERFSYNC and F_FULLFSYNC. The barrier alone
//! does not establish durability. Never settle an intent or return success
//! between the two calls.

use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[must_use]
pub(super) enum ParentSync {
    Ordinary,
    Full(File),
}

pub(in crate::state) fn local_apfs(file: &File) -> bool {
    let mut info = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: the file stays open and the output is read only on success.
    if unsafe { libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) } != 0 {
        return false;
    }
    let info = unsafe { info.assume_init() };
    info.f_flags & libc::MNT_LOCAL as u32 != 0
        && info.f_fstypename[..5] == (*b"apfs\0").map(|byte| byte as libc::c_char)
}

#[cfg(test)]
type BeforeFlush = fn(libc::c_int) -> io::Result<()>;
#[cfg(test)]
thread_local! {
    pub(in crate::state) static BEFORE_FLUSH: std::cell::Cell<Option<BeforeFlush>> =
        const { std::cell::Cell::new(None) };
}

fn flush(file: &File, command: libc::c_int) -> io::Result<()> {
    #[cfg(test)]
    if let Some(before) = BEFORE_FLUSH.get() {
        before(command)?;
    }
    loop {
        // SAFETY: both sync commands take a live descriptor and no argument.
        if unsafe { libc::fcntl(file.as_raw_fd(), command) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) fn stage(file: &File, parent: &Path, hook: bool) -> io::Result<ParentSync> {
    if hook && local_apfs(file) {
        let dir = File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(parent)?;
        if dir.metadata()?.dev() != file.metadata()?.dev() {
            return Err(io::Error::other("Hook staging volume changed"));
        }
        match flush(file, libc::F_BARRIERFSYNC) {
            Ok(()) => return Ok(ParentSync::Full(dir)),
            Err(error)
                if matches!(
                    error.raw_os_error(),
                    Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::ENOTTY | libc::EINVAL)
                ) => {}
            Err(error) => return Err(error),
        }
    }
    file.sync_all()?;
    Ok(ParentSync::Ordinary)
}

#[test]
fn ordinary_writes_and_unsupported_barriers_keep_both_original_syncs() {
    let root = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    BEFORE_FLUSH.set(Some(|_| panic!("ordinary write used hook barrier")));
    let sync = stage(file.as_file(), root.path(), false).unwrap();
    assert!(matches!(sync, ParentSync::Ordinary));
    sync.finish(root.path()).unwrap();
    BEFORE_FLUSH.set(Some(|command| {
        assert_eq!(command, libc::F_BARRIERFSYNC);
        Err(io::Error::from_raw_os_error(libc::ENOTSUP))
    }));
    let sync = stage(file.as_file(), root.path(), true).unwrap();
    assert!(matches!(sync, ParentSync::Ordinary));
    sync.finish(root.path()).unwrap();
    BEFORE_FLUSH.set(None);
}

#[test]
fn a_replaced_parent_cannot_finish_the_ordered_write() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("original");
    fs::create_dir(&path).unwrap();
    let file = tempfile::NamedTempFile::new_in(&path).unwrap();
    if !local_apfs(file.as_file()) {
        return;
    }
    let sync = stage(file.as_file(), &path, true).unwrap();
    assert!(matches!(sync, ParentSync::Full(_)));
    file.persist(path.join("record")).unwrap();
    fs::rename(&path, root.path().join("retired")).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(sync.finish(&path).is_err());
}

impl ParentSync {
    pub(super) fn finish(self, parent: &Path) -> io::Result<()> {
        let Self::Full(dir) = self else {
            return crate::platform::sync_dir(parent);
        };
        flush(&dir, libc::F_FULLFSYNC)?;
        let pinned = dir.metadata()?;
        let current = fs::metadata(parent)?;
        if (pinned.dev(), pinned.ino()) != (current.dev(), current.ino()) {
            return Err(io::Error::other("Hook publication directory changed"));
        }
        Ok(())
    }
}
