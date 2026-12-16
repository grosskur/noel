//! A case the oracle can't exercise: input waiting in the terminal
//! before noel starts, as opposed to keys sent after the first redraw.
#![cfg(target_os = "macos")]

use std::process::Command;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags, fcntl_setfl, open};
use rustix::io::{Errno, FdFlags, fcntl_setfd, read, write};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcgetattr, tcsetwinsize};

#[test]
fn switch_buffer_typed_during_startup() {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let slave = open(
        ptsname(&master, Vec::new()).unwrap().as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .unwrap();
    tcsetwinsize(
        &slave,
        Winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
    let before = tcgetattr(&slave).unwrap();
    assert_eq!(write(&master, b"\x18b").unwrap(), 2);
    fcntl_setfl(&master, OFlags::NONBLOCK).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_noel"))
        .arg("-Q")
        .env_clear()
        .env("TERM", "xterm-256color")
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave.try_clone().unwrap())
        .spawn()
        .unwrap();

    let mut output = Vec::new();
    let mut buf = [0; 4096];
    let mut prompted = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match read(&master, &mut buf) {
            Ok(0) => break,
            Ok(n) => output.extend_from_slice(&buf[..n]),
            Err(Errno::AGAIN) => std::thread::sleep(Duration::from_millis(5)),
            Err(Errno::INTR) => continue,
            Err(_) => break,
        }
        if !prompted && String::from_utf8_lossy(&output).contains("Switch to buffer") {
            prompted = true;
            // Cancel the prompt and exit.
            if write(&master, b"\x07\x18\x03") != Ok(3) {
                break;
            }
        }
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success() && prompted, "{status}: {output:?}");
            assert_eq!(tcgetattr(&slave).unwrap().local_modes, before.local_modes);
            return;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!(
        "terminal session failed: {}",
        String::from_utf8_lossy(&output)
    );
}
