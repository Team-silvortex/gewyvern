use leserpentd::MAX_IPC_SOCKET_PATH_BYTES;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct Temp(pub PathBuf);

pub fn fixture_name(pid: u32, sequence: u32) -> String {
    // Keep the socket budget constant across retries and separate adjacent
    // PIDs' first allocations. Exclusive mkdir below still owns uniqueness.
    format!("lv{:08x}", pid.rotate_left(16).wrapping_add(sequence))
}

impl Temp {
    pub fn create(socket: Option<&str>) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let scratch = std::env::temp_dir();
        let cargo = Path::new(env!("CARGO_TARGET_TMPDIR"));
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = fixture_name(std::process::id(), n);
            let path = choose(&scratch, cargo, &name, socket)
                .expect("IPC fixture needs a shorter TMPDIR or CARGO_TARGET_DIR");
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create fixture directory {path:?}: {e}"),
            }
        }
    }
}

// Check the actual encoded pathname including separators and the socket leaf.
// File-only tests should keep using the caller's scratch directory.
pub fn choose(scratch: &Path, cargo: &Path, name: &str, socket: Option<&str>) -> Option<PathBuf> {
    [scratch, cargo]
        .map(|base| base.join(name))
        .into_iter()
        .find(|dir| {
            socket.is_none_or(|leaf| dir.join(leaf).as_os_str().len() <= MAX_IPC_SOCKET_PATH_BYTES)
        })
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
