//! Moving a conversation to another account of the same agent: a private
//! copy in the target account's profile, which the switch continues there as
//! a native fork. The source files are only read, and checked unchanged after
//! the copy.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub(in crate::state) fn supported(agent: &str) -> bool {
    matches!(agent, "claude" | "codex")
}

/// Where the target account's agent looks for this conversation: Claude's
/// project folder of the session's launch directory, or Codex's dated
/// sessions folder (the source rollout's own date when it has one).
pub(in crate::state) fn target_path(record: &Value, target_home: &Path, source: &Path) -> Result<PathBuf> {
    let id = string(record, "conversation_id");
    match string(record, "agent") {
        "claude" => Ok(target_home
            .join("projects")
            .join(crate::cli::claude_history_folder(string(record, "launch_dir")))
            .join(format!("{id}.jsonl"))),
        "codex" => {
            let file = source.file_name().ok_or("the conversation file has no name")?;
            let dated: Vec<String> = source
                .ancestors()
                .skip(1)
                .take(3)
                .filter_map(|dir| dir.file_name().and_then(|name| name.to_str()).map(str::to_owned))
                .collect();
            let digits = |part: &String, len: usize| part.len() == len && part.chars().all(|c| c.is_ascii_digit());
            let (year, month, day) = match dated.as_slice() {
                [day, month, year] if digits(year, 4) && digits(month, 2) && digits(day, 2) => {
                    (year.clone(), month.clone(), day.clone())
                }
                _ => {
                    let today = chrono::Local::now();
                    (today.format("%Y").to_string(), today.format("%m").to_string(), today.format("%d").to_string())
                }
            };
            Ok(target_home.join("sessions").join(year).join(month).join(day).join(file))
        }
        _ => Err("this agent cannot move its conversation to another account".into()),
    }
}

fn digest(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// The session's conversation file and where the target account's agent
/// looks for it, when that copy can be made: nothing is written.
pub(in crate::state) fn check(record: &Value, target_home: &Path) -> Result<(PathBuf, PathBuf)> {
    let id = string(record, "conversation_id");
    if id.is_empty() {
        return Err("the session has no confirmed conversation to move".into());
    }
    let source = PathBuf::from(string(record, "transcript"));
    let named = source.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(id));
    if !source.is_file() || !named {
        return Err("the conversation file is unavailable".into());
    }
    let target = target_path(record, target_home, &source)?;
    if target == source {
        return Err("the conversation already belongs to this account".into());
    }
    if target.exists() && digest(&target)? != digest(&source)? {
        return Err("the target account already has a different copy of this conversation".into());
    }
    Ok((source, target))
}

/// Copies the session's current conversation into `target_home`. An
/// identical copy already there is reused; a different one refuses.
pub(in crate::state) fn copy(record: &Value, target_home: &Path) -> Result<PathBuf> {
    let (source, target) = check(record, target_home)?;
    let id = string(record, "conversation_id");
    let before = digest(&source)?;
    let mut created = false;
    if target.exists() {
        if digest(&target)? != before {
            return Err("the target account already has a different copy of this conversation".into());
        }
    } else {
        let directory = target.parent().ok_or("invalid conversation path")?;
        storage::private_dir(directory)?;
        let temporary = directory.join(format!(".{id}.{}.tmp", uuid::Uuid::new_v4()));
        let written = (|| {
            let mut input = std::fs::File::open(&source).map_err(|e| e.to_string())?;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            crate::platform::private_open(&mut options);
            let mut output = options.open(&temporary).map_err(|e| e.to_string())?;
            std::io::copy(&mut input, &mut output).map_err(|e| e.to_string())?;
            output.flush().map_err(|e| e.to_string())?;
            output.sync_all().map_err(|e| e.to_string())?;
            std::fs::rename(&temporary, &target).map_err(|e| e.to_string())
        })();
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        created = true;
    }
    if digest(&source)? != before || digest(&target)? != before {
        if created {
            let _ = std::fs::remove_file(&target);
        }
        return Err("the conversation changed while it was copied; try again".into());
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_target_path_uses_the_launch_dir_slug() {
        let record = json!({"agent":"claude","conversation_id":"c1","launch_dir":"/srv/w/zerus"});
        assert_eq!(target_path(&record, Path::new("/acc/next"), Path::new("/acc/work/projects/x/c1.jsonl")).unwrap(),
                   PathBuf::from("/acc/next/projects/-srv-w-zerus/c1.jsonl"));
        let codex = json!({"agent":"codex","conversation_id":"c2"});
        assert_eq!(target_path(&codex, Path::new("/acc/next"), Path::new("/acc/work/sessions/2026/11/28/rollout-x-c2.jsonl")).unwrap(),
                   PathBuf::from("/acc/next/sessions/2026/11/28/rollout-x-c2.jsonl"));
        assert!(target_path(&json!({"agent":"kimi"}), Path::new("/a"), Path::new("/b")).is_err());
    }

    #[test]
    fn different_existing_copy_refuses_and_identical_one_is_reused() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("work/projects/p/c1.jsonl");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "{\"turn\":1}\n").unwrap();
        let record = json!({"agent":"claude","conversation_id":"c1","launch_dir":"/w","transcript":source});
        let next = root.path().join("next");
        let copied = copy(&record, &next).unwrap();
        assert_eq!(copied, next.join("projects/-w/c1.jsonl"));
        assert_eq!(std::fs::read(&copied).unwrap(), b"{\"turn\":1}\n");
        assert_eq!(copy(&record, &next).unwrap(), copied);
        std::fs::write(&copied, "{\"turn\":2}\n").unwrap();
        assert_eq!(check(&record, &next).unwrap_err(), "the target account already has a different copy of this conversation");
        assert_eq!(copy(&record, &next).unwrap_err(), "the target account already has a different copy of this conversation");
        assert_eq!(std::fs::read(&source).unwrap(), b"{\"turn\":1}\n");
        // A copy into the account that already holds it is not a transfer.
        let home = root.path().join("same");
        let own = home.join("projects/-w/c1.jsonl");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "x\n").unwrap();
        let mut same = record.clone();
        same["transcript"] = json!(own);
        assert_eq!(copy(&same, &home).unwrap_err(), "the conversation already belongs to this account");
    }
}
