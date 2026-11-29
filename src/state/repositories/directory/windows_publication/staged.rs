//! Stream into one original CREATE_NEW handle in the final pinned parent.
//! A same-parent NOREPLACE rename consumes staging; no path hard-link or
//! reopened write handle to a pinned parent is involved.
use super::{create_private_source, rename, validate_name, Directory, File, Result};
#[cfg(test)]
use std::path::PathBuf;
use std::{cell::Cell, os::windows::io::AsRawHandle};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Pending,
    Attempted,
    Published,
    Retired,
}

pub(in crate::state) struct Staged<'a> {
    directory: &'a Directory,
    original_file: File,
    pub(in crate::state) file: File,
    name: String,
    original: (u64, u64),
    target: Option<String>,
    state: Cell<State>,
}

// Expected streaming/flush changes the write timestamp. Custody compares only
// the immutable volume/file ID, while copy_prepared separately checks the
// post-stream size, full Stamp and source/destination digest.
fn object(file: &File) -> Result<(u64, u64)> {
    let identity = crate::platform::FileIdentity::of(file).map_err(|e| e.to_string())?;
    Ok((identity.device, identity.inode))
}

impl<'a> Staged<'a> {
    pub(in crate::state) fn create(directory: &'a Directory) -> Result<Self> {
        directory.verify()?;
        let name = format!(".zerus-conversation-{}.tmp", uuid::Uuid::new_v4());
        // The shared creator verifies inherited ownership/DACL, regular-file
        // shape and one link BEFORE the caller may write any conversation bytes.
        let original_file = create_private_source(&directory.path.join(&name))?;
        directory.verify()?;
        let original = object(&original_file)?;
        // Streaming gets a duplicate of the same file object. The original
        // CREATE_NEW handle stays private and retained for native effects,
        // even if a caller replaces its public streaming File.
        let file = original_file.try_clone().map_err(|e| e.to_string())?;
        Ok(Self {
            directory,
            original_file,
            file,
            name,
            original,
            target: None,
            state: Cell::new(State::Pending),
        })
    }

    fn same_original(&self, name: &str) -> Result<()> {
        self.directory.verify()?;
        let named = self.directory.read_private(name)?;
        if object(&self.original_file)? != self.original
            || object(&self.file)? != self.original
            || object(&named)? != self.original
        {
            return Err("The original conversation staging file changed; retained without publication or cleanup".into());
        }
        self.directory.verify()
    }

    fn verify_published(&self) -> Result<()> {
        self.same_original(
            self.target
                .as_deref()
                .ok_or("Missing original publication name")?,
        )?;
        match std::fs::symlink_metadata(self.directory.path.join(&self.name)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
            Ok(_) => Err(
                "The consumed conversation staging name reappeared; retained without cleanup"
                    .into(),
            ),
        }
    }

    pub(in crate::state) fn publish(&mut self, name: &str) -> Result<()> {
        self.publish_then(name, |_| Ok(()))
    }

    pub(in crate::state) fn publish_then(
        &mut self,
        name: &str,
        after: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<()> {
        validate_name(name)?;
        if self.state.get() != State::Pending {
            return Err(
                "Conversation publication was already attempted; inspect both accounts".into(),
            );
        }
        self.same_original(&self.name)?;
        self.original_file.sync_all().map_err(|e| e.to_string())?;
        // An ambiguous result retains the original object. Never infer a name
        // to unlink and never retry the native rename after it was attempted.
        self.state.set(State::Attempted);
        // SAFETY: this SAME synchronous CREATE_NEW handle has DELETE access;
        // a checked simple name with NULL RootDirectory stays in its original
        // pinned parent. False selects only NOREPLACE, never Ex or fallback.
        unsafe { rename(&self.original_file, name, false) }.map_err(|e| e.to_string())?;
        self.target = Some(name.to_owned());
        self.state.set(State::Published);
        self.original_file.sync_all().map_err(|e| e.to_string())?;
        after(self)?;
        self.verify_published()
    }

    pub(in crate::state) fn cleanup(&self) -> Result<()> {
        match self.state.get() {
            State::Retired => return Ok(()),
            State::Attempted => {
                return Err("Conversation publication is unconfirmed; retained for review".into())
            }
            State::Published => self.verify_published()?,
            State::Pending => {
                self.same_original(&self.name)?;
                let info = FILE_DISPOSITION_INFO { DeleteFile: true };
                // SAFETY: original owned CREATE_NEW/DELETE file, validated
                // before this effect; no path is reopened for deletion.
                // The file disappears only when its retained handle closes.
                if unsafe {
                    SetFileInformationByHandle(
                        self.original_file.as_raw_handle(),
                        FileDispositionInfo,
                        (&info as *const FILE_DISPOSITION_INFO).cast(),
                        std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
                    )
                } == 0
                {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
        self.state.set(State::Retired);
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::state) fn private_for_test(&self) -> Result<bool> {
        crate::platform::verify_private_file(&self.file).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    pub(in crate::state) fn substitute_for_test(&self) -> PathBuf {
        let path = self.directory.path.join(&self.name);
        if self.state.get() == State::Pending {
            self.same_original(&self.name).unwrap();
            let retained = path.with_extension("retained");
            let name = retained.file_name().unwrap().to_str().unwrap();
            validate_name(name).unwrap();
            // SAFETY: private fault on this exact original CREATE_NEW handle,
            // same pinned parent and generated absent NOREPLACE destination.
            unsafe { rename(&self.original_file, name, false) }.unwrap();
        }
        // After publication the old staging name is absent, rather than a
        // second hard-link to the original. Plant only the foreign arrival.
        std::fs::write(&path, b"foreign staging bytes").unwrap();
        path
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_streamed_original_publishes_without_reopening_the_pinned_parent() {
        let root = tempfile::tempdir().unwrap();
        crate::platform::private_dir(root.path()).unwrap();
        let parent = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
        let mut staged = Staged::create(&parent).unwrap();
        assert!(staged.private_for_test().unwrap());
        let identity = crate::platform::FileIdentity::of(&staged.file).unwrap();
        staged.file.write_all(b"first").unwrap();
        staged.file.write_all(b" second").unwrap();
        let temporary = parent.path.join(&staged.name);
        staged.publish("conversation").unwrap();
        assert!(!temporary.exists());
        assert_eq!(
            crate::platform::FileIdentity::of(&parent.read_private("conversation").unwrap())
                .unwrap(),
            identity
        );
        assert_eq!(
            std::fs::read(parent.path.join("conversation")).unwrap(),
            b"first second"
        );
        staged.cleanup().unwrap();
        drop(staged);
        assert_eq!(std::fs::read_dir(&parent.path).unwrap().count(), 1);
        parent.verify().unwrap();
    }

    #[test]
    fn a_changed_write_timestamp_keeps_original_publication_and_abandonment() {
        for publish in [false, true] {
            let root = tempfile::tempdir().unwrap();
            crate::platform::private_dir(root.path()).unwrap();
            let parent =
                Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
            let mut staged = Staged::create(&parent).unwrap();
            let temporary = parent.path.join(&staged.name);
            let before = crate::platform::FileIdentity::of(&staged.file).unwrap();
            staged.file.write_all(b"expected streamed content").unwrap();
            staged.file.sync_all().unwrap();
            // Advance the native timestamp deterministically while both
            // original handles stay held; no scheduler timing or sleep.
            let advanced = std::time::UNIX_EPOCH
                + std::time::Duration::from_secs(u64::try_from(before.modified).unwrap() + 3600);
            staged.file.set_modified(advanced).unwrap();
            let after = crate::platform::FileIdentity::of(&staged.file).unwrap();
            assert!(after.modified > before.modified, "{before:?} -> {after:?}");
            assert_eq!((after.device, after.inode), (before.device, before.inode));
            if publish {
                staged.publish("conversation").unwrap();
                assert_eq!(
                    std::fs::read(parent.path.join("conversation")).unwrap(),
                    b"expected streamed content"
                );
            }
            staged.cleanup().unwrap();
            drop(staged);
            assert!(!temporary.exists());
            assert_eq!(
                std::fs::read_dir(&parent.path).unwrap().count(),
                usize::from(publish)
            );
        }
    }

    #[test]
    fn a_replaced_writer_cannot_adopt_a_foreign_named_original() {
        let root = tempfile::tempdir().unwrap();
        crate::platform::private_dir(root.path()).unwrap();
        let parent = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
        let mut staged = Staged::create(&parent).unwrap();
        staged.file.write_all(b"original").unwrap();
        let foreign = staged.substitute_for_test();
        // Even replacing the public streaming File with a real DELETE-capable
        // handle to the foreign named object cannot replace creation identity.
        let guard = super::super::Target::open(&parent, &staged.name)
            .unwrap()
            .unwrap();
        let original = std::mem::replace(&mut staged.file, guard.file);
        let refusal = staged.publish("conversation").unwrap_err();
        assert!(
            refusal.contains("original conversation staging file changed"),
            "{refusal}"
        );
        drop(staged);
        assert!(!parent.path.join("conversation").exists());
        assert_eq!(std::fs::read(&foreign).unwrap(), b"foreign staging bytes");
        assert_eq!(
            std::fs::read(foreign.with_extension("retained")).unwrap(),
            b"original"
        );
        assert!(crate::platform::verify_private_file(&original).unwrap());
    }

    #[test]
    fn an_abandoned_original_is_deleted_by_its_own_handle_only() {
        let root = tempfile::tempdir().unwrap();
        crate::platform::private_dir(root.path()).unwrap();
        let parent = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
        let mut staged = Staged::create(&parent).unwrap();
        staged.file.write_all(b"unfinished").unwrap();
        let temporary = parent.path.join(&staged.name);
        parent.write_new("foreign", b"untouched").unwrap();
        staged.cleanup().unwrap();
        drop(staged);
        assert!(!temporary.exists());
        assert_eq!(
            std::fs::read(parent.path.join("foreign")).unwrap(),
            b"untouched"
        );
        assert_eq!(std::fs::read_dir(&parent.path).unwrap().count(), 1);
    }

    #[test]
    fn a_late_target_never_replaces_or_adopts_and_retains_the_attempted_source() {
        let root = tempfile::tempdir().unwrap();
        crate::platform::private_dir(root.path()).unwrap();
        let parent = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
        let mut staged = Staged::create(&parent).unwrap();
        staged.file.write_all(b"original").unwrap();
        let temporary = parent.path.join(&staged.name);
        parent.write_new("conversation", b"late arrival").unwrap();
        assert!(staged.publish("conversation").is_err());
        assert!(staged.cleanup().is_err());
        drop(staged);
        assert_eq!(std::fs::read(&temporary).unwrap(), b"original");
        assert_eq!(
            std::fs::read(parent.path.join("conversation")).unwrap(),
            b"late arrival"
        );
    }
}
