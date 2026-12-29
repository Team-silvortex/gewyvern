use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

pub(crate) struct SocketDirectory(PathBuf);

impl SocketDirectory {
    pub(crate) fn new() -> Self {
        // macOS allows 103 bytes for the entire socket path. The isolated
        // test runner's TMPDIR alone can take 92 of them.
        let root = std::env::temp_dir();
        for id in 0..=u8::MAX {
            let path = root.join(format!("{:x}.{id:x}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create private socket fixture: {e}"),
            }
        }
        panic!("no free socket fixture directory");
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn socket(&self) -> PathBuf {
        self.path().join("s")
    }
}

impl Drop for SocketDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
