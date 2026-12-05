//! The helper must not outlive the app. webOS kills apps without warning; when that happened
//! the helper kept downloading in the background until the TV rebooted. Closing its stdin is
//! what the OS does when the app dies, however it dies.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn helper_exits_when_parent_pipe_closes_while_still_starting() {
    let cache = std::env::temp_dir().join(format!("nier-p2p-test-{}", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_nier-p2p"))
        // A torrent nobody has: the helper is still looking it up when the "app" dies.
        .args(["--hash", "0000000000000000000000000000000000000001", "--exit-with-parent", "--cache"])
        .arg(&cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start nier-p2p");

    std::thread::sleep(Duration::from_millis(800));
    drop(child.stdin.take()); // what the OS does when the app is killed

    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(st) = child.try_wait().expect("wait") {
            break Some(st);
        }
        if Instant::now() > deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = std::fs::remove_dir_all(&cache);
    assert!(status.is_some(), "nier-p2p kept running after its parent went away");
    assert!(!cache.join("window").exists(), "nier-p2p left its pieces behind");
}
