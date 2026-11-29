//! Making an entry this user owns private again, in place.
//!
//! A folder below the profile normally inherits an owner-only ACL, but not
//! always: a folder on a second drive inherits Authenticated Users Modify,
//! and Codex's Windows sandbox grants its own group read access on
//! `~/.local`, which every folder below inherits. Zerus then refused its own
//! state ("must be private") with no way out but icacls. `repair_private`
//! removes the excess grants from the owning user's entry and protects that
//! DACL from parent inheritance.
use super::{
    file_information, open_relative, process::current_user, verify_guarded_directory,
    verify_private_directory, verify_private_file, Private,
};
use crate::platform::PrivateRepair;
use std::fs;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use windows_sys::Wdk::Storage::FileSystem::{NtSetSecurityObject, FILE_DIRECTORY_FILE, FILE_OPEN};
use windows_sys::Win32::Foundation::{LocalFree, RtlNtStatusToDosError, ERROR_SUCCESS};
use windows_sys::Win32::Security::Authorization::{
    GetSecurityInfo, SetEntriesInAclW, EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT,
    TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    DeleteAce, GetAce, GetLengthSid, InitializeSecurityDescriptor, IsWellKnownSid,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, WinBuiltinAdministratorsSid,
    WinCreatorOwnerRightsSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
    DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE, NO_INHERITANCE, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_TRAVERSE, READ_CONTROL, WRITE_DAC,
};

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
struct Acl(*mut ACL);
impl Drop for Acl {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0 as *mut _);
        }
    }
}

/// Makes the entry at `path` private when this user owns it and it is only
/// too open: it removes foreign grants and protects the remaining DACL. It
/// never follows a link; the content and the owner stay. Another owner, a reparse
/// point, another kind of entry or a second link is refused and the entry is
/// left as it is.
pub fn repair_private(path: &Path, kind: Private) -> io::Result<PrivateRepair> {
    let path = std::path::absolute(path)?;
    let Some(name) = path.file_name() else {
        return Ok(PrivateRepair::Refused("the entry has no leaf name".into()));
    };
    let ancestry = match pin_parent(&path) {
        Ok(ancestry) => ancestry,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData
            ) =>
        {
            return Ok(PrivateRepair::Refused(error.to_string()));
        }
        Err(error) => return Err(error),
    };
    let parent = ancestry.last().expect("the Windows root is held");
    let open = |access| open_relative(parent, name, access, FILE_OPEN, 0);
    let user =
        current_user().ok_or_else(|| io::Error::other("this user's identity is unavailable"))?;
    if !verify_guarded_directory(parent)? {
        return Ok(PrivateRepair::Refused(
            "the original parent is not owned and guarded by this user".into(),
        ));
    }
    // Looked at first through a handle that changes nothing.
    let entry = open(READ_CONTROL | FILE_READ_ATTRIBUTES)?;
    let info = file_information(&entry)?;
    let attributes = info.dwFileAttributes;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Ok(PrivateRepair::Refused(
            "it is a link or reparse point".into(),
        ));
    }
    let directory = attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    match kind {
        Private::Directory if !directory => {
            return Ok(PrivateRepair::Refused("it is not a folder".into()))
        }
        Private::File if directory => {
            return Ok(PrivateRepair::Refused("it is a folder, not a file".into()))
        }
        Private::File if info.nNumberOfLinks != 1 => {
            return Ok(PrivateRepair::Refused(format!(
                "the file has {} links",
                info.nNumberOfLinks
            )));
        }
        _ => {}
    }
    let original = security(&entry)?;
    match original.owner.as_deref() {
        Some(owner) if owner == user => {}
        Some(owner) => {
            return Ok(PrivateRepair::Refused(format!(
                "it is owned by {}",
                account_label(owner)
            )))
        }
        None => return Ok(PrivateRepair::Refused("it has no owner".into())),
    }
    let foreign = match original.foreign_grants(user) {
        Ok(foreign) => foreign,
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            return Ok(PrivateRepair::Refused(error.to_string()));
        }
        Err(error) => return Err(error),
    };
    if !original.dacl.is_null() && foreign.is_empty() {
        return Ok(PrivateRepair::Private);
    }
    // Changed through a second handle that names the same file: never one
    // renamed into its place meanwhile.
    let writer = match open(READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES) {
        Ok(writer) => writer,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return Ok(PrivateRepair::Refused(format!(
                "this user cannot change its permissions ({error})"
            )));
        }
        Err(error) => return Err(error),
    };
    let same = file_information(&writer)?;
    if (
        same.dwVolumeSerialNumber,
        same.nFileIndexHigh,
        same.nFileIndexLow,
    ) != (
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ) || same.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (same.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && same.nNumberOfLinks != 1)
    {
        return Ok(PrivateRepair::Refused(
            "it changed while it was checked".into(),
        ));
    }
    // Check the current DACL on the exact write handle, preserving the owner's
    // existing mask and every deny ACE. Holding the name is separate evidence.
    let current = security(&writer)?;
    if current.owner.as_deref() != Some(user) {
        return Ok(PrivateRepair::Refused(
            "its owner changed while it was checked".into(),
        ));
    }
    let removed = match current.foreign_grants(user) {
        Ok(removed) => removed,
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            return Ok(PrivateRepair::Refused(error.to_string()));
        }
        Err(error) => return Err(error),
    };
    if !current.dacl.is_null() && removed.is_empty() {
        return Ok(PrivateRepair::Private);
    }
    let replacement = current
        .dacl
        .is_null()
        .then(|| owner_only_acl(user))
        .transpose()?;
    let dacl = if let Some(replacement) = &replacement {
        replacement.0
    } else {
        for (index, _) in removed.iter().rev() {
            // The ACL is a private allocation returned by GetSecurityInfo.
            if unsafe { DeleteAce(current.dacl, *index) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        current.dacl
    };
    if let Err(error) = set_object_dacl(&writer, dacl) {
        return Ok(PrivateRepair::Refused(format!(
            "its permissions could not be changed ({error})"
        )));
    }
    let private = if directory {
        verify_private_directory(&writer)?
    } else {
        verify_private_file(&writer)?
    };
    if !private {
        return Ok(PrivateRepair::Refused(
            "it is still open after the repair".into(),
        ));
    }
    let grants = if replacement.is_some() {
        vec!["Everyone (no DACL)".into()]
    } else {
        removed.into_iter().map(|(_, label)| label).collect()
    };
    Ok(PrivateRepair::Repaired(grants))
}

fn set_object_dacl(file: &fs::File, dacl: *mut ACL) -> io::Result<()> {
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let descriptor = std::ptr::addr_of_mut!(descriptor).cast();
    // This low-level handle operation sets the leaf only. SetSecurityInfo can
    // propagate removal of an inherited grant to children of a directory.
    let code = unsafe {
        if InitializeSecurityDescriptor(descriptor, 1) == 0
            || SetSecurityDescriptorDacl(descriptor, 1, dacl, 0) == 0
            || SetSecurityDescriptorControl(descriptor, SE_DACL_PROTECTED, SE_DACL_PROTECTED) == 0
        {
            return Err(io::Error::last_os_error());
        }
        NtSetSecurityObject(file.as_raw_handle(), DACL_SECURITY_INFORMATION, descriptor)
    };
    if code < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(code) } as i32,
        ));
    }
    Ok(())
}

fn pin_parent(path: &Path) -> io::Result<Vec<fs::File>> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "The entry needs an absolute native folder path",
        )
    };
    let parent = path.parent().ok_or_else(invalid)?;
    let root = parent.ancestors().last().ok_or_else(invalid)?;
    if !root.is_absolute()
        || !matches!(root.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
    {
        return Err(invalid());
    }
    let access = READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_TRAVERSE;
    let anchor = fs::OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(root)?;
    check_ancestor(&anchor)?;
    let mut held = vec![anchor];
    for component in parent
        .strip_prefix(root)
        .map_err(|_| invalid())?
        .components()
    {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        let directory = open_relative(
            held.last().expect("the Windows root is held"),
            name,
            access,
            FILE_OPEN,
            FILE_DIRECTORY_FILE,
        )?;
        check_ancestor(&directory)?;
        held.push(directory);
    }
    Ok(held)
}

fn check_ancestor(file: &fs::File) -> io::Result<()> {
    let attributes = file_information(file)?.dwFileAttributes;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || attributes & FILE_ATTRIBUTE_DIRECTORY == 0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "An ancestor is not a real directory or is a reparse point",
        ));
    }
    Ok(())
}

/// An ACL with one entry: this user's FullControl, with no inheritance so the
/// write stays confined to the repaired object and never propagates to
/// existing children whose ownership and DACLs were not verified.
fn owner_only_acl(user: &[u8]) -> io::Result<Acl> {
    let access = EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_ALL_ACCESS,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: NO_INHERITANCE,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: user.as_ptr() as *mut u16,
            ..Default::default()
        },
    };
    let mut acl: *mut ACL = std::ptr::null_mut();
    let code = unsafe { SetEntriesInAclW(1, &access, std::ptr::null(), &mut acl) };
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(Acl(acl))
}

struct EntrySecurity {
    owner: Option<Vec<u8>>,
    dacl: *mut ACL,
    _descriptor: Descriptor,
}

fn security(file: &fs::File) -> io::Result<EntrySecurity> {
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let code = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    let descriptor = Descriptor(descriptor);
    let owner = if owner.is_null() {
        None
    } else {
        Some(unsafe { sid_bytes(owner) }.to_vec())
    };
    Ok(EntrySecurity {
        owner,
        dacl,
        _descriptor: descriptor,
    })
}

/// The entry's raw DACL bytes, for a byte-for-byte preservation check. A null
/// DACL is an empty snapshot. A real ACL always has at least its header.
#[cfg(test)]
fn dacl_bytes(file: &fs::File) -> io::Result<Vec<u8>> {
    let snapshot = security(file)?;
    let dacl = snapshot.dacl;
    if dacl.is_null() {
        return Ok(Vec::new());
    }
    let size = unsafe { (*dacl).AclSize as usize };
    Ok(unsafe { std::slice::from_raw_parts(dacl as *const u8, size) }.to_vec())
}

impl EntrySecurity {
    /// The positions of ordinary allow ACEs the leaf grants to another SID.
    /// Unknown effective entries may encode denial, so do not rewrite them.
    fn foreign_grants(&self, user: &[u8]) -> io::Result<Vec<(u32, String)>> {
        if self.dacl.is_null() {
            return Ok(Vec::new());
        }
        let mut open = Vec::new();
        // The live descriptor owns the OS-validated ACL and every ACE.
        unsafe {
            for index in 0..u32::from((*self.dacl).AceCount) {
                let mut ace = std::ptr::null_mut();
                if GetAce(self.dacl, index, &mut ace) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let header = &*(ace as *const ACE_HEADER);
                if u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
                    || header.AceType == ACCESS_DENIED_ACE_TYPE
                {
                    continue;
                }
                if header.AceType != ACCESS_ALLOWED_ACE_TYPE {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "The existing ACL contains an unsupported access rule",
                    ));
                }
                let sid =
                    std::ptr::addr_of!((*(ace as *const ACCESS_ALLOWED_ACE)).SidStart) as PSID;
                let trusted = sid_bytes(sid) == user
                    || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                    || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
                    || IsWellKnownSid(sid, WinCreatorOwnerRightsSid) != 0;
                if !trusted {
                    open.push((index, account_label(sid_bytes(sid))));
                }
            }
        }
        Ok(open)
    }
}

/// `DOMAIN\name (S-1-...)`, or the SID alone when no account is found.
fn account_label(sid: &[u8]) -> String {
    use windows_sys::Win32::Security::{LookupAccountSidW, SID_NAME_USE};
    let text = sid_string(sid);
    let mut name = [0u16; 256];
    let mut domain = [0u16; 256];
    let (mut name_len, mut domain_len) = (name.len() as u32, domain.len() as u32);
    let mut kind: SID_NAME_USE = 0;
    let found = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid.as_ptr() as PSID,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    } != 0;
    if !found {
        return text;
    }
    let name = String::from_utf16_lossy(&name[..name_len as usize]);
    let domain = String::from_utf16_lossy(&domain[..domain_len as usize]);
    if domain.is_empty() {
        format!("{name} ({text})")
    } else {
        format!("{domain}\\{name} ({text})")
    }
}

fn sid_string(sid: &[u8]) -> String {
    let revision = sid.first().copied().unwrap_or(1);
    let count = sid.get(1).copied().unwrap_or(0) as usize;
    let authority = (2..8).fold(0u64, |value, index| {
        (value << 8) | u64::from(sid.get(index).copied().unwrap_or(0))
    });
    let subs: Vec<String> = (0..count)
        .map(|index| {
            let at = 8 + index * 4;
            let bytes = [0, 1, 2, 3].map(|offset| sid.get(at + offset).copied().unwrap_or(0));
            u32::from_le_bytes(bytes).to_string()
        })
        .collect();
    format!("S-{revision}-{authority}-{}", subs.join("-"))
}

/// # Safety
/// `sid` points to a valid SID.
unsafe fn sid_bytes<'a>(sid: PSID) -> &'a [u8] {
    std::slice::from_raw_parts(sid as *const u8, GetLengthSid(sid) as usize)
}

#[cfg(test)]
mod tests {
    use super::super::verify_private;
    use super::*;
    use windows_sys::Win32::Security::GetSecurityDescriptorControl;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ADD_FILE, FILE_SHARE_DELETE, FILE_SHARE_WRITE,
    };

    fn open_for_acl(path: &Path) -> fs::File {
        fs::OpenOptions::new()
            .access_mode(READ_CONTROL)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .unwrap()
    }

    fn snapshot(path: &Path) -> Vec<u8> {
        dacl_bytes(&open_for_acl(path)).unwrap()
    }

    fn dacl_is_protected(path: &Path) -> bool {
        let security = security(&open_for_acl(path)).unwrap();
        let mut control = 0;
        let mut revision = 0;
        assert_ne!(
            unsafe {
                GetSecurityDescriptorControl(security._descriptor.0, &mut control, &mut revision)
            },
            0
        );
        control & SE_DACL_PROTECTED != 0
    }

    fn icacls(path: &Path, args: &[&str]) {
        let output = std::process::Command::new("icacls")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_folder_and_file_this_user_owns_are_made_private_and_a_link_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("state");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("record.json");
        fs::write(&file, b"{}").unwrap();
        for (path, kind) in [(&folder, Private::Directory), (&file, Private::File)] {
            match repair_private(path, kind).unwrap() {
                PrivateRepair::Private | PrivateRepair::Repaired(_) => {}
                refused => panic!("{path:?}: {refused:?}"),
            }
            assert!(verify_private(path, kind).unwrap(), "{path:?}");
            assert_eq!(
                repair_private(path, kind).unwrap(),
                PrivateRepair::Private,
                "{path:?} again"
            );
        }
        assert!(matches!(
            repair_private(&folder, Private::File).unwrap(),
            PrivateRepair::Refused(_)
        ));
        assert!(matches!(
            repair_private(&file, Private::Directory).unwrap(),
            PrivateRepair::Refused(_)
        ));
    }

    #[test]
    fn a_folder_owned_by_another_account_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("foreign");
        fs::create_dir(&folder).unwrap();
        // Give BUILTIN\Users ownership; the runner needs SeRestorePrivilege to
        // stage this, so a runner without it reports the gap instead of
        // passing the refusal it could not exercise.
        let status = std::process::Command::new("icacls")
            .arg(&folder)
            .args(["/setowner", "*S-1-5-32-545"])
            .status()
            .unwrap();
        if !status.success() {
            eprintln!("skipping: icacls could not give another account ownership");
            return;
        }
        assert!(matches!(
            repair_private(&folder, Private::Directory).unwrap(),
            PrivateRepair::Refused(_)
        ));
    }

    #[test]
    fn a_junctioned_parent_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        fs::create_dir(&real).unwrap();
        let junction = dir.path().join("junction");
        std::os::windows::fs::symlink_dir(&real, &junction).unwrap();
        let child = junction.join("state");
        fs::create_dir(&child).unwrap();
        assert!(matches!(
            repair_private(&child, Private::Directory).unwrap(),
            PrivateRepair::Refused(_)
        ));
    }

    #[test]
    fn a_reparse_ancestor_above_the_immediate_parent_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        fs::create_dir(&real).unwrap();
        let middle = real.join("middle");
        fs::create_dir(&middle).unwrap();
        // The route to the leaf traverses `junction` as a higher ancestor,
        // above the immediate parent `middle`.
        let junction = dir.path().join("junction");
        std::os::windows::fs::symlink_dir(&real, &junction).unwrap();
        let leaf = junction.join("middle").join("state");
        fs::create_dir(&leaf).unwrap();
        let original = middle.join("state");
        icacls(&original, &["/grant", "*S-1-5-32-545:(OI)(CI)RX"]);
        let before = snapshot(&original);
        assert!(matches!(
            repair_private(&leaf, Private::Directory).unwrap(),
            PrivateRepair::Refused(_)
        ));
        assert_eq!(before, snapshot(&original));
    }

    #[test]
    fn a_held_ancestor_cannot_be_replaced_before_the_relative_leaf_open() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        let replacement = dir.path().join("replacement");
        let leaf = original.join("middle/state");
        let other_leaf = replacement.join("middle/state");
        fs::create_dir_all(&leaf).unwrap();
        fs::create_dir_all(&other_leaf).unwrap();
        icacls(&other_leaf, &["/grant", "*S-1-5-32-545:(OI)(CI)RX"]);
        let before = snapshot(&leaf);
        let other_before = snapshot(&other_leaf);
        let ancestry = pin_parent(&leaf).unwrap();
        assert!(fs::rename(&original, dir.path().join("moved")).is_err());
        assert!(fs::rename(&replacement, &original).is_err());
        let entry = open_relative(
            ancestry.last().unwrap(),
            leaf.file_name().unwrap(),
            READ_CONTROL | FILE_READ_ATTRIBUTES,
            FILE_OPEN,
            FILE_DIRECTORY_FILE,
        )
        .unwrap();
        assert_eq!(before, dacl_bytes(&entry).unwrap());
        assert_eq!(other_before, snapshot(&other_leaf));
    }

    #[test]
    fn repair_never_grants_the_owner_new_data_access() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("limited");
        fs::create_dir(&folder).unwrap();
        let user = sid_string(current_user().unwrap());
        icacls(
            &folder,
            &["/inheritance:r", "/grant:r", &format!("*{user}:RX")],
        );
        icacls(&folder, &["/grant", "*S-1-5-32-545:RX"]);
        let data_writer = || {
            fs::OpenOptions::new()
                .access_mode(FILE_ADD_FILE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(&folder)
        };
        assert_eq!(
            data_writer().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(matches!(
            repair_private(&folder, Private::Directory).unwrap(),
            PrivateRepair::Repaired(_)
        ));
        assert!(verify_private(&folder, Private::Directory).unwrap());
        assert_eq!(
            data_writer().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn an_unrelated_child_keeps_its_acl() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("state");
        fs::create_dir(&folder).unwrap();
        // A foreign grant the child inherits from the folder before the repair.
        let status = std::process::Command::new("icacls")
            .arg(&folder)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)RX"])
            .status()
            .unwrap();
        assert!(
            status.success(),
            "icacls could not grant the folder read access"
        );
        let child = folder.join("child.txt");
        fs::write(&child, b"x").unwrap();
        // Open the child to snapshot its inherited DACL before the leaf repair.
        assert!(!dacl_is_protected(&folder));
        assert!(!verify_private(&child, Private::File).unwrap());
        let before = snapshot(&child);
        // The repair actually rewrites the folder and does not touch the child.
        assert!(matches!(
            repair_private(&folder, Private::Directory).unwrap(),
            PrivateRepair::Repaired(_)
        ));
        assert!(
            verify_private(&folder, Private::Directory).unwrap(),
            "the folder must be repaired"
        );
        assert!(dacl_is_protected(&folder));
        let after = snapshot(&child);
        assert_eq!(
            before, after,
            "the child's inherited DACL must be byte-for-byte preserved"
        );
    }
}
