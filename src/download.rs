//! Explicit remote file downloads. SFTP preserves path bytes; local publication
//! is atomic and never exposes a partial transfer as the requested file.
mod preview;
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
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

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
    let temporary = if let Some(limit) = preview_limit {
        preview::transfer(config, host, path, limit, temporary.as_file().try_clone()?)?;
        temporary
    } else {
        download(config, host, path, temporary)?
    };
    platform::make_private(temporary.as_file())?;
    temporary.as_file().sync_all()?;
    let bytes = fs::metadata(temporary.path())?.len();
    platform::persist(temporary, destination)
        .map_err(|e| Error::new(1, format!("Cannot save the downloaded file: {}", e.error)))?;
    println!(
        "{}",
        json!({"host":host,"path":path,"local_path":output,"bytes":bytes})
    );
    Ok(0)
}

fn download(config: &Config, host: &str, path: &str, temporary: tempfile::NamedTempFile) -> Result<tempfile::NamedTempFile> {
    let ssh = platform::ssh_program();
    // Keep Windows on the same OpenSSH distribution as its selected ssh.exe.
    let sibling = Path::new(&ssh).with_file_name(if cfg!(windows) { "scp.exe" } else { "scp" });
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
    #[cfg(not(windows))]
    transfer(command, Duration::from_secs(120))?;
    #[cfg(windows)]
    let temporary = windows_transfer(temporary, || transfer(command, Duration::from_secs(120)))?;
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

/// OpenSSH scp on Windows needs exclusive data access. Keep a metadata-only
/// handle that denies deletion/rename until the original file is open again.
#[cfg(windows)]
fn windows_transfer(
    temporary: tempfile::NamedTempFile,
    write: impl FnOnce() -> Result<()>,
) -> Result<tempfile::NamedTempFile> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    let (held, path) = temporary.into_parts();
    let pin = fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&path)?;
    let original = platform::FileIdentity::of(&held)?;
    let check = |file: &fs::File| -> Result<()> {
        let id = platform::FileIdentity::of(file)?;
        if (original.device, original.inode) != (id.device, id.inode) {
            return Err(Error::new(1, "The download destination changed."));
        }
        Ok(())
    };
    check(&pin)?;
    drop(held);
    write()?;
    let file = fs::OpenOptions::new().read(true).write(true).open(&path)?;
    check(&file)?;
    Ok(tempfile::NamedTempFile::from_parts(file, path))
}

#[cfg(all(test, windows))]
#[test]
fn windows_scp_can_write_exclusively_but_cannot_replace_the_file() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::io::Write;
    for fail in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let path = temp.path().to_owned();
        let result = windows_transfer(temp, || {
            assert!(fs::rename(&path, dir.path().join("moved")).is_err());
            let mut out = fs::OpenOptions::new().write(true).share_mode(0).open(&path)?;
            out.write_all(b"frame")?;
            if fail { return Err(Error::new(1, "transfer interrupted")); }
            Ok(())
        });
        if fail {
            assert!(result.is_err());
            assert!(!path.exists());
        } else {
            let saved = result.unwrap();
            assert_eq!(fs::read(saved.path()).unwrap(), b"frame");
        }
    }
}
