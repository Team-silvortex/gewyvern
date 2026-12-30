use std::ffi::OsStr;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use super::fixtures::{ADMIN, IPC, Target, Temp};

pub(super) struct Process(pub(super) Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn free_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

pub(super) fn start(
    daemon: &OsStr,
    dir: &Temp,
    token: &str,
    targets: &[(&str, &Target)],
    address: SocketAddr,
) -> Process {
    let socket = dir.0.join("sock");
    let mut command = Command::new(daemon);
    command
        .env_clear()
        .env("GEWY_API_ADMIN_TOKEN", ADMIN)
        .env("LESERPENT_IPC_TOKEN", IPC)
        .env("LESERPENT_REMOTE_TOKEN", token)
        .arg("--database")
        .arg(dir.0.join("state"))
        .arg("--socket")
        .arg(&socket)
        .arg("--remote-listen")
        .arg(address.to_string())
        .arg("--remote-cert")
        .arg(dir.0.join("ca"))
        .arg("--remote-key")
        .arg(dir.0.join("key"));
    for (id, target) in targets {
        command
            .arg("--gewyvern-target")
            .arg(format!("{id}={}", target.address));
    }
    let mut server = Process(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !socket.exists()
        || TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err()
    {
        if let Some(status) = server.0.try_wait().unwrap() {
            panic!("fixture daemon exited before readiness: {status}");
        }
        assert!(
            Instant::now() < deadline,
            "fixture daemon readiness timeout; IPC present: {}",
            socket.exists()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

/// A crash leaves the SQLite owner lease intact. Do not edit it to shorten the test.
pub(super) fn refused_restart(daemon: &OsStr, dir: &Temp) -> Instant {
    let result = Command::new(daemon)
        .env_clear()
        .env("LESERPENT_IPC_TOKEN", IPC)
        .arg("--database")
        .arg(dir.0.join("state"))
        .arg("--socket")
        .arg(dir.0.join("sock"))
        .arg("--once")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let message = String::from_utf8(result.stderr).unwrap();
    let delay = message
        .trim()
        .split_once("retry_after_ms=")
        .expect("owner lease retry hint")
        .1
        .parse::<u64>()
        .unwrap();
    assert!((1..=30_000).contains(&delay));
    Instant::now() + Duration::from_millis(delay + 100)
}
