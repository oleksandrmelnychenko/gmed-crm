#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PORT_IN_USE: i32 = 3;
const PORT_IN_USE_TRIES: u32 = 5;

fn main() {
    let Some(program) = std::env::current_exe().ok().and_then(|exe| {
        let name = if cfg!(windows) {
            "gmed-scan.exe"
        } else {
            "gmed-scan"
        };
        exe.parent().map(|dir| dir.join(name))
    }) else {
        return;
    };
    let mut pause = Duration::from_secs(2);
    let mut port_taken = 0;
    loop {
        let started = Instant::now();
        let mut command = Command::new(&program);
        command
            .arg("serve")
            .arg("--exit-on-stdin-close")
            .args(std::env::args_os().skip(1))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let code = match command.spawn() {
            Ok(mut child) => {
                let _stdin = child.stdin.take();
                child.wait().ok().and_then(|status| status.code())
            }
            Err(_) => None,
        };
        if code == Some(PORT_IN_USE) {
            port_taken += 1;
            if port_taken >= PORT_IN_USE_TRIES {
                return;
            }
        } else {
            port_taken = 0;
        }
        pause = if started.elapsed() > Duration::from_secs(300) {
            Duration::from_secs(2)
        } else {
            (pause * 2).min(Duration::from_secs(60))
        };
        sleep(pause);
    }
}
