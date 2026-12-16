//! An ordinary foreground start after the previous window has saved its
//! drafts and stopped accepting activations. Never replay a navigation target.
use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION};
use zerus_client_core::desktop::windows::image::PinnedImage;

struct Launch {
    image: PinnedImage,
    hgs: Option<PathBuf>,
}

impl Launch {
    fn prepare(args: &[String]) -> io::Result<Self> {
        // SAFETY: a query handle to this process only, owned once on success.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, 0, std::process::id()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        let image = PinnedImage::for_process(&process)?;
        let Ok(crate::cli::Command::Run(options)) = crate::cli::parse(args) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        Ok(Self {
            image,
            hgs: options.hgs,
        })
    }

    fn command(&self) -> io::Result<Command> {
        self.image.revalidate()?;
        let mut next = Command::new(self.image.path());
        next.arg("--sessions");
        if let Some(hgs) = &self.hgs {
            next.arg("--hgs").arg(hgs);
        }
        Ok(next)
    }

    fn spawn(&self) -> io::Result<()> {
        // The normal single-instance guard is retained through actual exit.
        // Its handoff wait reacquires the guard after both listeners close.
        self.command()?.spawn().map(drop)
    }
}

struct Pending(Mutex<Option<Arc<Launch>>>);

pub fn request(app: &AppHandle) -> Result<(), String> {
    if crate::actions::blocked() {
        return Err("replay_transport_unavailable".into());
    }
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let launch = Arc::new(Launch::prepare(&args).map_err(|e| e.to_string())?);
    // Only the quit which won the existing exit handshake can arm a restart.
    crate::exit_flush::quit_with_flush_then(app, 0, move |app| {
        app.manage(Pending(Mutex::new(Some(launch.clone()))));
    });
    Ok(())
}

pub fn after_release(app: &AppHandle) {
    if let Some(pending) = app.try_state::<Pending>() {
        let launch = pending
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(launch) = launch {
            if let Err(error) = launch.spawn() {
                eprintln!("zerus-client: could not reopen Zerus: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relaunch_opens_the_same_image_and_preserves_only_the_explicit_cli() {
        let cli = r"C:\Zerus example\hgs.exe";
        let launch = Launch::prepare(
            &["--background", "--terminal", "unused", "--hgs", cli].map(String::from),
        )
        .unwrap();
        let next = launch.command().unwrap();
        assert_eq!(
            std::fs::canonicalize(next.get_program()).unwrap(),
            std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap()
        );
        assert_eq!(
            next.get_args().collect::<Vec<_>>(),
            ["--sessions", "--hgs", cli]
        );
        assert!(Launch::prepare(&["--install-login-item".into()]).is_err());
    }
}
