//! A bounded private conversation copy into the selected account. Publication
//! never replaces an existing destination, including one that arrived late.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const CONVERSATION_BYTES: u64 = 256 << 20;
const IO_TIME: Duration = Duration::from_secs(10);

pub(in crate::state) fn supported(agent: &str) -> bool {
    matches!(agent, "claude" | "codex")
}

/// Where the target account's agent looks for this conversation: Claude's
/// project folder of the session's launch directory, or Codex's dated
/// sessions folder (the source rollout's own date when it has one).
pub(in crate::state) fn target_path(
    record: &Value,
    target_home: &Path,
    source: &Path,
) -> Result<PathBuf> {
    let id = string(record, "conversation_id");
    match string(record, "agent") {
        "claude" => Ok(target_home
            .join("projects")
            .join(crate::cli::claude_history_folder(string(
                record,
                "launch_dir",
            )))
            .join(format!("{id}.jsonl"))),
        "codex" => {
            let file = source
                .file_name()
                .ok_or("the conversation file has no name")?;
            let dated: Vec<String> = source
                .ancestors()
                .skip(1)
                .take(3)
                .filter_map(|dir| {
                    dir.file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned)
                })
                .collect();
            let digits = |part: &String, len: usize| {
                part.len() == len && part.chars().all(|c| c.is_ascii_digit())
            };
            let (year, month, day) = match dated.as_slice() {
                [day, month, year] if digits(year, 4) && digits(month, 2) && digits(day, 2) => {
                    (year.clone(), month.clone(), day.clone())
                }
                _ => {
                    let today = chrono::Local::now();
                    (
                        today.format("%Y").to_string(),
                        today.format("%m").to_string(),
                        today.format("%d").to_string(),
                    )
                }
            };
            Ok(target_home
                .join("sessions")
                .join(year)
                .join(month)
                .join(day)
                .join(file))
        }
        _ => Err("this agent cannot move its conversation to another account".into()),
    }
}

fn time_left(until: Instant) -> Result<()> {
    if Instant::now() >= until {
        return Err("conversation validation exceeded its time limit".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    identity: crate::platform::FileIdentity,
    bytes: u64,
}

fn regular(path: &Path, until: Instant) -> Result<(std::fs::File, Stamp)> {
    time_left(until)?;
    let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("a conversation must be a regular file, never a link or special file".into());
    }
    if metadata.len() > CONVERSATION_BYTES {
        return Err("conversation exceeds the 256 MiB copy limit".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    let file = crate::platform::no_follow(&mut options)
        .open(path)
        .map_err(|e| e.to_string())?;
    let (identity, metadata) =
        crate::platform::FileIdentity::with_metadata(&file).map_err(|e| e.to_string())?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > CONVERSATION_BYTES
    {
        return Err("the conversation file changed before it could be read".into());
    }
    time_left(until)?;
    Ok((
        file,
        Stamp {
            identity,
            bytes: metadata.len(),
        },
    ))
}

/// No-follow, size-bounded streaming with deadline checks around every chunk,
/// plus an open-object and final path witness. No full history is held in RAM.
fn read_regular(
    path: &Path,
    until: Instant,
    mut consume: impl FnMut(&[u8]) -> Result<()>,
) -> Result<String> {
    let (mut file, before) = regular(path, until)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    while total < before.bytes {
        time_left(until)?;
        let remaining = (before.bytes - total).min(buffer.len() as u64) as usize;
        let count = file
            .read(&mut buffer[..remaining])
            .map_err(|e| e.to_string())?;
        time_left(until)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > before.bytes || total > CONVERSATION_BYTES {
            return Err("the conversation grew while it was read".into());
        }
        consume(&buffer[..count])?;
        hasher.update(&buffer[..count]);
    }
    let (identity, metadata) =
        crate::platform::FileIdentity::with_metadata(&file).map_err(|e| e.to_string())?;
    let (_, current) = regular(path, until)?;
    if total != before.bytes
        || metadata.len() != before.bytes
        || identity != before.identity
        || current != before
    {
        return Err("the conversation changed while it was read".into());
    }
    time_left(until)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn digest(path: &Path, until: Instant) -> Result<String> {
    read_regular(path, until, |_| Ok(()))
}

#[derive(Debug)]
pub(in crate::state) enum Admission {
    Ready(Prepared),
    Unavailable(&'static str),
}

/// The destination's original absence or exact object survives the pause.
/// An entry that appears or changes after admission is never adopted.
#[derive(Debug)]
pub(in crate::state) struct Prepared {
    source: PathBuf,
    target: PathBuf,
    destination: Option<Stamp>,
}

/// Only a missing/unlocatable source permits the documented study-prompt
/// fallback. Unsafe objects, conflicting destinations and failed validation
/// refuse before pause/archive, instead of silently choosing another action.
pub(in crate::state) fn check(record: &Value, target_home: &Path) -> Result<Admission> {
    check_until(record, target_home, Instant::now() + IO_TIME)
}

fn check_until(record: &Value, target_home: &Path, until: Instant) -> Result<Admission> {
    time_left(until)?;
    let id = string(record, "conversation_id");
    if id.is_empty() {
        return Err("the session has no confirmed conversation to move".into());
    }
    let source = PathBuf::from(string(record, "transcript"));
    let named = source
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.contains(id));
    if !named {
        return Ok(Admission::Unavailable(
            "the conversation file is unavailable",
        ));
    }
    match std::fs::symlink_metadata(&source) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Admission::Unavailable(
                "the conversation file is unavailable",
            ))
        }
        Err(error) => return Err(error.to_string()),
        Ok(_) => {
            regular(&source, until)?;
        }
    }
    let target = target_path(record, target_home, &source)?;
    if target == source {
        return Ok(Admission::Unavailable(
            "the conversation already belongs to this account",
        ));
    }
    let destination = match std::fs::symlink_metadata(&target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
        Ok(_) => {
            let (_, original) = regular(&target, until)?;
            if digest(&target, until)? != digest(&source, until)? {
                return Err(
                    "the target account already has a different copy of this conversation".into(),
                );
            }
            if regular(&target, until)?.1 != original {
                return Err("the destination changed during preflight".into());
            }
            Some(original)
        }
    };
    time_left(until)?;
    Ok(Admission::Ready(Prepared {
        source,
        target,
        destination,
    }))
}

pub(in crate::state) fn copy(prepared: &Prepared) -> Result<PathBuf> {
    copy_prepared(prepared, |_| Ok(()))
}

#[cfg(test)]
fn copy_checked(record: &Value, target_home: &Path) -> Result<PathBuf> {
    copy_before_publish(record, target_home, |_| Ok(()))
}

#[cfg(test)]
fn copy_before_publish(
    record: &Value,
    target_home: &Path,
    before_publish: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    match check(record, target_home)? {
        Admission::Ready(prepared) => copy_prepared(&prepared, before_publish),
        Admission::Unavailable(reason) => Err(reason.into()),
    }
}

fn copy_prepared(
    prepared: &Prepared,
    before_publish: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let until = Instant::now() + IO_TIME;
    let source = &prepared.source;
    let target = &prepared.target;
    let before = digest(source, until)?;
    match (prepared.destination, std::fs::symlink_metadata(target)) {
        (Some(original), Ok(_)) => {
            if regular(target, until)?.1 != original
                || digest(target, until)? != before
                || regular(target, until)?.1 != original
            {
                return Err("the preflight destination changed before copying".into());
            }
        }
        (None, Ok(_)) => return Err("a conversation destination appeared after preflight".into()),
        (None, Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            let directory = target.parent().ok_or("invalid conversation path")?;
            storage::private_dir(directory)?;
            let prefix = ".zerus-conversation-";
            let mut temporary = tempfile::Builder::new()
                .prefix(prefix)
                .suffix(".tmp")
                .tempfile_in(directory)
                .map_err(|e| e.to_string())?;
            let copied = read_regular(source, until, |bytes| {
                temporary.write_all(bytes).map_err(|e| e.to_string())
            })?;
            if copied != before {
                return Err("the conversation changed while it was copied".into());
            }
            temporary.flush().map_err(|e| e.to_string())?;
            temporary.as_file().sync_all().map_err(|e| e.to_string())?;
            before_publish(target)?;
            if digest(source, until)? != before {
                return Err("the conversation changed while it was copied".into());
            }
            // tempfile implements no-clobber publication per platform, with
            // a portable refusal fallback. A late original always wins.
            let published = temporary.persist_noclobber(target).map_err(|e| {
                format!(
                    "the conversation destination could not be published without replacement: {}",
                    e.error
                )
            })?;
            drop(published);
            crate::platform::sync_dir(directory).map_err(|e| e.to_string())?;
        }
        (_, Err(error)) => return Err(format!("the preflight destination changed: {error}")),
    }
    if digest(source, until)? != before || digest(target, until)? != before {
        // Once published, retain the copy on uncertainty. Removing by path
        // could delete a different native writer's newly replaced original.
        return Err(
            "the conversation changed while it was copied; inspect both accounts before retrying"
                .into(),
        );
    }
    time_left(until)?;
    Ok(target.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_target_path_uses_the_launch_dir_slug() {
        let record = json!({"agent":"claude","conversation_id":"c1","launch_dir":"/srv/w/zerus"});
        assert_eq!(
            target_path(
                &record,
                Path::new("/acc/next"),
                Path::new("/acc/work/projects/x/c1.jsonl")
            )
            .unwrap(),
            PathBuf::from("/acc/next/projects/-srv-w-zerus/c1.jsonl")
        );
        let codex = json!({"agent":"codex","conversation_id":"c2"});
        assert_eq!(
            target_path(
                &codex,
                Path::new("/acc/next"),
                Path::new("/acc/work/sessions/2026/11/28/rollout-x-c2.jsonl")
            )
            .unwrap(),
            PathBuf::from("/acc/next/sessions/2026/11/28/rollout-x-c2.jsonl")
        );
        assert!(target_path(&json!({"agent":"kimi"}), Path::new("/a"), Path::new("/b")).is_err());
    }

    #[test]
    fn conversation_validation_has_a_byte_and_time_bound() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("c1.jsonl");
        let file = std::fs::File::create(&source).unwrap();
        file.set_len(CONVERSATION_BYTES + 1).unwrap();
        let record =
            json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        assert!(check(&record, &next).unwrap_err().contains("256 MiB"));
        assert!(!next.exists());
        drop(file);
        std::fs::write(&source, "original").unwrap();
        let mut chunks = 0;
        let until = Instant::now();
        assert!(read_regular(&source, until, |_| {
            chunks += 1;
            Ok(())
        })
        .unwrap_err()
        .contains("time limit"));
        assert_eq!(chunks, 0);
        assert!(check_until(&record, &next, until)
            .unwrap_err()
            .contains("time limit"));
        assert!(!next.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_destination_is_never_hashed_or_reused() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("c1.jsonl");
        std::fs::write(&source, "original").unwrap();
        let record =
            json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        let target = target_path(&record, &next, &source).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&source, &target).unwrap();
        assert!(check(&record, &next).unwrap_err().contains("regular file"));
        assert!(copy_checked(&record, &next)
            .unwrap_err()
            .contains("regular file"));
        assert!(std::fs::symlink_metadata(&target)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read(&source).unwrap(), b"original");
    }

    #[test]
    fn an_identical_destination_that_arrives_after_admission_is_not_adopted() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("c1.jsonl");
        std::fs::write(&source, "original").unwrap();
        let record =
            json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        let Admission::Ready(prepared) = check(&record, &next).unwrap() else {
            panic!("available source")
        };
        std::fs::create_dir_all(prepared.target.parent().unwrap()).unwrap();
        std::fs::write(&prepared.target, "original").unwrap();
        assert!(copy(&prepared)
            .unwrap_err()
            .contains("appeared after preflight"));
        assert_eq!(std::fs::read(&prepared.target).unwrap(), b"original");
        assert_eq!(std::fs::read(&source).unwrap(), b"original");
    }

    #[test]
    fn a_destination_that_arrives_after_preflight_is_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("work/c1.jsonl");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        let original = b"{\"turn\":1}\n";
        std::fs::write(&source, original).unwrap();
        let record =
            json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        let target = target_path(&record, &next, &source).unwrap();
        assert!(!target.exists());
        let concurrent = b"{\"turn\":\"another native writer\"}\n";
        let result = copy_before_publish(&record, &next, |path| {
            assert_eq!(path, target);
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .unwrap();
            file.write_all(concurrent).unwrap();
            file.sync_all().unwrap();
            Ok(())
        });
        assert!(
            result.is_err(),
            "a late destination must refuse publication"
        );
        assert_eq!(std::fs::read(&target).unwrap(), concurrent);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert!(std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")));
    }

    #[test]
    fn different_existing_copy_refuses_and_identical_one_is_reused() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("work/projects/p/c1.jsonl");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "{\"turn\":1}\n").unwrap();
        let record =
            json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        let copied = copy_checked(&record, &next).unwrap();
        assert_eq!(copied, next.join("projects/-w/c1.jsonl"));
        assert_eq!(std::fs::read(&copied).unwrap(), b"{\"turn\":1}\n");
        assert_eq!(copy_checked(&record, &next).unwrap(), copied);
        std::fs::write(&copied, "{\"turn\":2}\n").unwrap();
        assert_eq!(
            check(&record, &next).unwrap_err(),
            "the target account already has a different copy of this conversation"
        );
        assert_eq!(
            copy_checked(&record, &next).unwrap_err(),
            "the target account already has a different copy of this conversation"
        );
        assert_eq!(std::fs::read(&source).unwrap(), b"{\"turn\":1}\n");
        // A copy into the account that already holds it is not a transfer.
        let home = root.path().join("same");
        let own = home.join("projects/-w/c1.jsonl");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "x\n").unwrap();
        let mut same = record.clone();
        same["transcript"] = json!(own);
        assert_eq!(
            copy_checked(&same, &home).unwrap_err(),
            "the conversation already belongs to this account"
        );
    }
}
