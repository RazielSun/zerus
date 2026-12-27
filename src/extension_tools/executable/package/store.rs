//! One compact snapshot. A directory lock survives renames and keeps a run
//! pinned through worker settlement. Readers never initialize a store.
use super::{issue, mismatch, sha, Entry, Result, MAX_INSTALLED};
use crate::platform;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use zerus_file_lock::OwnedLock;

const LIMIT: usize = 256 * 1024;
const FILE: &str = "packages.json";

fn error() -> Value {
    issue("storage", "Check the private Wasm store, permissions and current snapshot. Never retry a write without reading wasm list.")
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    revision: u64,
    packages: Vec<Entry>,
}

// Detect interrupted or accidental changes to control fields as well as
// package bytes. This checksum is not an authority over same-user writers.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u8,
    inventory: Inventory,
    checksum: String,
}

impl Inventory {
    fn checksum(&self) -> Result<String> {
        Ok(sha(&serde_json::to_string(self).map_err(|_| error())?))
    }

    fn verify(&self) -> Result<()> {
        if self.revision == 0
            || self.revision >= (1 << 53)
            || self.packages.len() > MAX_INSTALLED
            || self.revision < self.packages.len() as u64
        {
            return Err(error());
        }
        let mut previous = "";
        for row in &self.packages {
            if row.package.id.as_str() <= previous || sha(&row.package.canonical()?) != row.digest {
                return Err(error());
            }
            row.package.bytes().map_err(|_| error())?;
            previous = &row.package.id;
        }
        Ok(())
    }
}

struct Directory {
    lock: OwnedLock,
    path: PathBuf,
}

fn path() -> Result<PathBuf> {
    let root = std::env::var_os("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| platform::home_dir().map(|p| p.join(".local/share")))
        .filter(|p| {
            p.is_absolute()
                && p.parent().is_some()
                && !p.components().any(|c| c == Component::ParentDir)
        })
        .ok_or_else(error)?;
    Ok(root.join("hgs/wasm-metrics-v1"))
}

// Reject links, untrusted owners and writable ancestors. System temporary
// roots such as /tmp may be shared if the sticky bit protects the next name.
fn prepare(root: &Path, create: bool) -> Result<bool> {
    let mut path = PathBuf::new();
    for component in root.components() {
        path.push(component);
        #[cfg(target_os = "macos")]
        if path == Path::new("/var") || path == Path::new("/tmp") {
            // Fixed, system-owned aliases to /private/var and /private/tmp.
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Ok(false);
                }
                match fs::DirBuilder::new().mode(0o700).create(&path) {
                    Ok(()) => {
                        platform::sync_dir(path.parent().ok_or_else(error)?).map_err(|_| error())?
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(_) => return Err(error()),
                }
                fs::symlink_metadata(&path).map_err(|_| error())?
            }
            Err(_) => return Err(error()),
        };
        // SAFETY: geteuid has no arguments or preconditions.
        let uid = unsafe { libc::geteuid() };
        if !meta.is_dir()
            || (meta.uid() != 0 && meta.uid() != uid)
            || (meta.mode() & 0o022 != 0 && meta.mode() & 0o1000 == 0)
        {
            return Err(error());
        }
    }
    Ok(true)
}

impl Directory {
    fn open(create: bool) -> Result<Option<Self>> {
        let path = path()?;
        if !prepare(&path, create)? {
            return Ok(None);
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|_| error())?;
        if !platform::verify_private_directory(&file).map_err(|_| error())? {
            return Err(error());
        }
        fs2::FileExt::try_lock_exclusive(&file).map_err(|e| {
            if e.kind() == io::ErrorKind::WouldBlock {
                issue(
                    "busy",
                    "Another metric operation is in progress. Read wasm list after it settles.",
                )
            } else {
                error()
            }
        })?;
        let directory = Self {
            lock: OwnedLock::acquired(file),
            path,
        };
        directory.verify()?;
        Ok(Some(directory))
    }

    fn verify(&self) -> Result<()> {
        let m = self.lock.file().metadata().map_err(|_| error())?;
        let p = fs::symlink_metadata(&self.path).map_err(|_| error())?;
        if p.dev() != m.dev() || p.ino() != m.ino() {
            return Err(error());
        }
        Ok(())
    }

    fn read(&self) -> Result<Inventory> {
        let path = self.path.join(FILE);
        match platform::verify_private(&path, platform::Private::File) {
            Ok(true) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Inventory::default()),
            _ => return Err(error()),
        }
        let file = platform::no_follow(OpenOptions::new().read(true))
            .open(path)
            .map_err(|_| error())?;
        if !platform::verify_private_file(&file).map_err(|_| error())? {
            return Err(error());
        }
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| error())?;
        if bytes.len() > LIMIT {
            return Err(error());
        }
        let record: Record = serde_json::from_slice(&bytes).map_err(|_| error())?;
        let inventory = &record.inventory;
        inventory.verify()?;
        if record.schema != 1
            || record.checksum != inventory.checksum()?
            || serde_json::to_vec(&record).map_err(|_| error())? != bytes
        {
            return Err(error());
        }
        Ok(record.inventory)
    }

    fn write(&self, inventory: Inventory) -> Result<()> {
        let checksum = inventory.checksum()?;
        let data = serde_json::to_vec(&Record {
            schema: 1,
            inventory,
            checksum,
        })
        .map_err(|_| error())?;
        if data.len() > LIMIT {
            return Err(error());
        }
        self.verify()?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.path).map_err(|_| error())?;
        if !platform::verify_private_file(temp.as_file()).map_err(|_| error())? {
            return Err(error());
        }
        temp.write_all(&data)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| error())?;
        self.verify()?;
        temp.persist(self.path.join(FILE)).map_err(|_| error())?;
        self.lock.file().sync_all().map_err(|_| {
            issue(
                "unknown",
                "The metric change may be visible. Check wasm list before any retry.",
            )
        })?;
        self.verify()
    }
}

pub(super) struct Store {
    directory: Option<Directory>,
    inventory: Inventory,
}

impl Store {
    pub(super) fn open(create: bool) -> Result<Self> {
        let directory = Directory::open(create)?;
        let inventory = directory
            .as_ref()
            .map(Directory::read)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            directory,
            inventory,
        })
    }

    pub(super) fn revision(&self) -> u64 {
        self.inventory.revision
    }
    pub(super) fn entries(&mut self) -> &mut Vec<Entry> {
        &mut self.inventory.packages
    }

    pub(super) fn find(&mut self, id: &str, digest: &str) -> Result<&mut Entry> {
        self.entries()
            .iter_mut()
            .find(|e| e.package.id == id && e.digest == digest)
            .ok_or_else(mismatch)
    }

    pub(super) fn snapshot(&self) -> Result<String> {
        let policy = super::catalog::embedded()?;
        let packages = self
            .inventory
            .packages
            .iter()
            .map(|entry| entry.summary(policy))
            .collect::<Vec<_>>();
        Ok(json!({"apiVersion":1,"revision":self.revision(),"packages":packages}).to_string())
    }

    pub(super) fn commit(mut self) -> Result<String> {
        self.inventory.revision += 1;
        self.inventory.verify()?;
        let reply = self.snapshot()?;
        self.directory.ok_or_else(error)?.write(self.inventory)?;
        Ok(reply)
    }
}
