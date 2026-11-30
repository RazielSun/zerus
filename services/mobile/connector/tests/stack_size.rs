//! The runtime's whole top-level async body is `Box::pin`'d so it lives on
//! the heap, not on the caller's stack. Windows reserves only 1 MiB for the
//! main thread against 8 MiB on Linux, so run the startup path on a 1 MiB
//! thread: a regression overflows on every platform, not only on Windows.
use std::sync::mpsc;
use std::time::Duration;

use zerus_mobile_connector::{config, run, start};

#[test]
fn the_runtime_startup_survives_a_one_mebibyte_stack() {
    let dir = std::env::temp_dir().join(format!("zerus-connector-stack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("connector.json");
    std::fs::write(
        &config_path,
        serde_json::json!({
            "server_url": "https://relay.example.test",
            "node_token": "fixture-token",
            "state_dir": dir.join("state"),
        })
        .to_string(),
    )
    .unwrap();
    let environment = config::Environment::current().unwrap();
    let started = start(&config_path, false, &environment, 1.0).unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let code = run(started);
            let _ = tx.send(code);
        })
        .unwrap();
    // The unreachable relay keeps the heartbeat and request loops retrying;
    // a stack overflow aborts the thread before it can send its exit code.
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(code) => {
            handle.join().unwrap();
            assert!(code <= 1, "the runtime exited with {code}");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            assert!(
                !handle.is_finished(),
                "the runtime overflowed its 1 MiB stack before the heartbeat"
            );
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            panic!("the runtime aborted before starting (stack overflow)");
        }
    }
    // The started runtime still holds the journal; the temporary state is
    // left for the OS to reap once this test binary exits.
}
