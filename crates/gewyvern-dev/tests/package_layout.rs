#![cfg(unix)]

use std::{
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn prebuilt_layout_runs_without_a_python_interpreter_or_cargo() {
    let dir = env::temp_dir().join(format!("gewy-layout-no-interpreter-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let scratch = Scratch(dir);
    let root = &scratch.0;
    let bins = root.join("bin");
    fs::create_dir(&bins).unwrap();
    for name in [
        "gewyvern",
        "gewyvern_socket_send",
        "gewyc",
        "gewyvern_ebpf_helper",
        "gewyvern_ebpf_provision",
        "python3",
        "cargo",
    ] {
        let path = bins.join(name);
        fs::write(&path, "#!/bin/sh\ntouch \"$UNEXPECTED_TOOL\"\nexit 95\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = env::join_paths(
        std::iter::once(bins.clone()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let out = root.join("out");
    let unexpected = root.join("unexpected");
    let result = Command::new("bash")
        .current_dir(repo)
        .args([
            "scripts/packaging/build_packages.sh",
            "--format",
            "all",
            "--layout-only",
            "--skip-build",
            "--out-dir",
        ])
        .arg(&out)
        .env("PATH", path)
        .env("GEWY_PACKAGE_TOOL", env!("CARGO_BIN_EXE_gewyvern-dev"))
        .env("GEWY_PACKAGE_BINARIES_ROOT", bins)
        .env("SOURCE_DATE_EPOCH", "1710000000")
        .env("GEWY_PACKAGE_NAME", "gewyvern")
        .env("UNEXPECTED_TOOL", &unexpected)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!unexpected.exists());
    let layout = fs::read_dir(out)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.is_dir() && p.join("stage").is_dir())
        .unwrap();
    let control = fs::read_to_string(layout.join("deb/DEBIAN/control")).unwrap();
    assert!(control.contains("Package: gewyvern\n"));
    let spec = fs::read_to_string(layout.join("rpmbuild/SPECS/gewyvern.spec")).unwrap();
    assert!(!control.contains("@VERSION@") && !spec.contains("@STAGE_ROOT@"));
    let exe = fs::metadata(layout.join("stage/usr/bin/gewyvern")).unwrap();
    assert_eq!((exe.mode() & 0o777, exe.mtime()), (0o755, 1710000000));
}
