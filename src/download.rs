//! Explicit remote file downloads. SFTP preserves path bytes; local publication
//! is atomic and never exposes a partial transfer as the requested file.
mod sftp;
use crate::{
    cli::{Error, Result},
    config::Config,
    platform,
};
use serde_json::json;
use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::Stdio,
    sync::mpsc,
    thread,
    time::Duration,
};
#[cfg(not(windows))]
use std::{process::Command, time::Instant};

pub fn dispatch(config: &Config, host: &str, args: &[String], dry: bool) -> Result<i32> {
    if dry {
        return Err(Error::new(1, "Downloads do not support --dry-run"));
    }
    if host.is_empty()
        || config.is_self(host)
        || !config.peers.iter().any(|p| p == host)
        || host.starts_with('-')
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return Err(Error::new(
            1,
            "Choose a configured remote machine for this download.",
        ));
    }
    let (mut path, mut output) = (None, None);
    let mut preview_limit = None;
    for pair in args.chunks(2) {
        if pair.len() != 2 || pair[1].is_empty() {
            return Err(usage());
        }
        match pair[0].as_str() {
            "--path" if path.is_none() => path = Some(pair[1].as_str()),
            "--output" if output.is_none() => output = Some(pair[1].as_str()),
            "--preview-max-bytes" if preview_limit.is_none() => {
                let bytes = pair[1].parse::<u64>().map_err(|_| usage())?;
                if !(1..=64 * 1024 * 1024).contains(&bytes) { return Err(usage()); }
                preview_limit = Some(bytes);
            }
            _ => return Err(usage()),
        }
    }
    let (Some(path), Some(output)) = (path, output) else {
        return Err(usage());
    };
    if !(path.starts_with('/') || path.starts_with("~/") || windows_absolute(path))
        || path.len() > 32768
        || path.chars().any(char::is_control)
    {
        return Err(Error::new(
            1,
            "The remote file needs an absolute path or a path starting with ~/ .",
        ));
    }
    let destination = Path::new(output);
    if destination.file_name().is_none() || destination.is_dir() {
        return Err(Error::new(1, "Choose a local file destination."));
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| Error::new(1, format!("Cannot prepare the local download: {e}")))?;
    #[cfg(windows)]
    let temporary = windows_transfer(temporary, |file| {
        sftp::transfer(config, host, path, preview_limit, file)
    })?;
    #[cfg(not(windows))]
    let temporary = if preview_limit.is_some() {
        sftp::transfer(config, host, path, preview_limit, temporary.as_file().try_clone()?)?;
        temporary
    } else {
        download(config, host, path, temporary)?
    };
    platform::make_private(temporary.as_file())?;
    temporary.as_file().sync_all()?;
    let bytes = temporary.as_file().metadata()?.len();
    platform::persist(temporary, destination)
        .map_err(|e| Error::new(1, format!("Cannot save the downloaded file: {}", e.error)))?;
    println!(
        "{}",
        json!({"host":host,"path":path,"local_path":output,"bytes":bytes})
    );
    Ok(0)
}

#[cfg(not(windows))]
fn download(config: &Config, host: &str, path: &str, temporary: tempfile::NamedTempFile) -> Result<tempfile::NamedTempFile> {
    let ssh = platform::ssh_program();
    let sibling = Path::new(&ssh).with_file_name("scp");
    let mut command = Command::new(if sibling.is_file() {
        sibling
    } else {
        "scp".into()
    });
    // -s explicitly selects SFTP. Never fall back to legacy SCP's remote shell
    // interpretation of filenames, and never interpolate paths into a shell.
    command.args(["-s", "-q", "-B", "-S"]).arg(ssh).args([
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ServerAliveInterval=10",
        "-o",
        "ServerAliveCountMax=2",
    ]);
    let options = crate::machines::ssh_options(config, host);
    for pair in options.as_chunks::<2>().0 {
        match pair[0].as_str() {
            "-l" => {
                command.args(["-o", &format!("User={}", pair[1])]);
            }
            "-p" => {
                command.args(["-P", &pair[1]]);
            }
            _ => {
                command.args(pair);
            }
        }
    }
    command
        .arg("--")
        .arg(format!("{host}:{}", sftp_path(path)))
        .arg(temporary.path());
    transfer(command, Duration::from_secs(120))?;
    Ok(temporary)
}

fn usage() -> Error {
    Error::new(
        1,
        "usage: hgs @host download --path REMOTE_PATH --output LOCAL_FILE",
    )
}

fn windows_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\')
}

#[cfg(not(windows))]
fn sftp_path(path: &str) -> String {
    let windows;
    let path = if windows_absolute(path) {
        windows = format!("/{}", path.replace('\\', "/"));
        windows.as_str()
    } else { path };
    let mut literal = String::new();
    for ch in path.chars() {
        if matches!(ch, '\\' | '*' | '?' | '[' | ']') {
            literal.push('\\');
        }
        literal.push(ch);
    }
    literal
}

#[cfg(not(windows))]
fn transfer(mut command: Command, timeout: Duration) -> Result<()> {
    command.stdin(Stdio::null()).stdout(Stdio::null());
    platform::own_process_group(&mut command);
    let mut ssh = platform::spawn_ssh(&mut command, false, false, true).map_err(|e| {
        Error::new(
            1,
            format!("Cannot start the file transfer (OpenSSH scp is required): {e}"),
        )
    })?;
    let mut errors = ssh.stderr.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.by_ref().take(4096).read_to_end(&mut text);
        let _ = io::copy(&mut errors, &mut io::sink());
        let _ = sender.send(text);
    });
    let deadline = Instant::now() + timeout;
    let result = loop {
        match ssh.child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(e) => break Err(Error::from(e)),
            _ if Instant::now() >= deadline => {
                break Err(Error::new(
                    1,
                    "Download timed out. The local destination was not changed.",
                ))
            }
            _ => thread::sleep(Duration::from_millis(20)),
        }
    };
    if result.is_err() {
        platform::kill_process_group(&mut ssh.child);
        let _ = ssh.child.wait();
    }
    let error = receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    if result?.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&error);
    let detail = detail.trim();
    Err(Error::new(
        1,
        if detail.is_empty() {
            "The file could not be downloaded. Check the path and SSH connection.".into()
        } else {
            detail.to_owned()
        },
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn sftp_globs_remain_literal_file_names() {
        assert_eq!(
            sftp_path("/files/report [1]*?.txt"),
            "/files/report \\[1\\]\\*\\?.txt"
        );
        assert_eq!(sftp_path("~/file\\name"), "~/file\\\\name");
        assert_eq!(sftp_path(r"C:\fixture folder\日本語\file [1].txt"), "/C:/fixture folder/日本語/file \\[1\\].txt");
        assert!(windows_absolute(r"C:\fixture"));
        assert!(windows_absolute("D:/fixture"));
        assert!(!windows_absolute("C:relative"));
        assert!(!windows_absolute("a/b"));
    }
    #[test]
    fn timeout_reaps_owned_transfer_and_reports_failure() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30 & wait"]);
        let started = Instant::now();
        let error = transfer(command, Duration::from_millis(100)).unwrap_err();
        assert!(error.message.contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}

/// Windows scp needs exclusive access to the data stream. A metadata-only
/// handle lets it in, but can also let a rename through. Keep the original
/// writer, exclude deletion with a data handle and use the SSH subsystem
/// directly. The child never needs a local destination path.
#[cfg(windows)]
fn windows_transfer(
    mut temporary: tempfile::NamedTempFile,
    write: impl FnOnce(fs::File) -> Result<()>,
) -> Result<tempfile::NamedTempFile> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let original = platform::FileIdentity::of(temporary.as_file())?;
    let pin = |temporary: &mut tempfile::NamedTempFile| -> Result<fs::File> {
        let handle = platform::refuse_link(&mut fs::OpenOptions::new())
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(temporary.path())?;
        let observed = platform::FileIdentity::of(&handle)?;
        if (original.device, original.inode) != (observed.device, observed.inode) {
            // The name no longer belongs to this transfer.
            temporary.disable_cleanup(true);
            return Err(Error::new(1, "The download destination changed."));
        }
        Ok(handle)
    };
    let guard = pin(&mut temporary)?;
    let result = write(temporary.as_file().try_clone()?);
    // Recheck the resolved path while the original is still held, even on failure.
    pin(&mut temporary)?;
    result?;
    drop(guard);
    Ok(temporary)
}

#[cfg(all(test, windows))]
#[test]
fn windows_sftp_writes_the_held_file_and_blocks_replacement_during_transfer() {
    use std::io::Write;
    for fail in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let path = temp.path().to_owned();
        let destination = dir.path().join("download");
        fs::write(&destination, b"previous").unwrap();
        let result = windows_transfer(temp, |mut out| {
            assert!(fs::rename(&path, dir.path().join("moved")).is_err());
            assert!(fs::remove_file(&path).is_err());
            out.write_all(b"frame")?;
            assert_eq!(fs::read(&path)?, b"frame");
            if fail { return Err(Error::new(1, "transfer interrupted")); }
            Ok(())
        });
        assert_eq!(fs::read(&destination).unwrap(), b"previous");
        if fail {
            assert_eq!(result.unwrap_err().message, "transfer interrupted");
        } else {
            platform::persist(result.unwrap(), &destination).unwrap();
            assert_eq!(fs::read(&destination).unwrap(), b"frame");
        }
        assert!(!path.exists());
    }
}

#[cfg(all(test, windows))]
#[test]
fn windows_sftp_refuses_a_replaced_temporary_name_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let original = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let replacement = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let (other, path) = replacement.into_parts();
    let name = path.to_owned();
    drop(other);
    fs::write(&name, b"other").unwrap();
    let mismatched = tempfile::NamedTempFile::from_parts(original.as_file().try_clone().unwrap(), path);
    let error = windows_transfer(mismatched, |_| panic!("unexpected write")).unwrap_err();
    assert_eq!(error.message, "The download destination changed.");
    assert_eq!(fs::read(&name).unwrap(), b"other");
}
