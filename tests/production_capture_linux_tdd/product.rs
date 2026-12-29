//! One pinned CLI for both UDP entry points and scoped TCP observers.
use super::http_status::until;
use super::*;

pub(super) fn command_version(command: &Path, arg: &str) -> String {
    let result = Command::new(command).env_clear().arg(arg).output().unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

// Keep the executable and protocol registry together even for extracted packages.
pub(super) struct CaptureProduct {
    pub(super) cli: PathBuf,
    pub(super) registry: PathBuf,
}

impl CaptureProduct {
    pub(super) fn workspace() -> Self {
        Self {
            cli: env!("CARGO_BIN_EXE_gewyvern").into(),
            registry: Path::new(env!("CARGO_MANIFEST_DIR")).join("protocols"),
        }
    }

    // Scoped TCP observers use the CLI's embedded program, not the DSL registry.
    pub(super) fn stage_cli(root: &Path, expected_sha256: &str, out: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let bytes = fs::read(root.join("usr/bin/gewyvern")).unwrap();
        assert_eq!(
            boundaries::hash(&bytes),
            expected_sha256,
            "unexpected packaged CLI"
        );
        let cli = out.join("gewyvern");
        fs::write(&cli, bytes).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o500)).unwrap();
        Self {
            cli,
            registry: out.join("protocols"),
        }
    }

    // Reject missing/drifted DSL before the CLI can fall back to host files.
    pub(super) fn stage_package(
        root: &Path,
        expected_sha256: &str,
        out: &Path,
        protocol: &str,
        entries: &[&str],
    ) -> Self {
        use boundaries::hash;
        let registry = out.join("protocols");
        let source = root.join("usr/share/gewyvern/protocols");
        let workspace = Self::workspace();
        for entry in entries {
            let dir = Path::new(protocol).join(entry);
            fs::create_dir_all(registry.join(&dir)).unwrap();
            for file in ["gewy.pkg", "main.gewy"] {
                let path = dir.join(file);
                let data = fs::read(source.join(&path)).unwrap();
                assert_eq!(
                    hash(&data),
                    hash(&fs::read(workspace.registry.join(&path)).unwrap()),
                    "{path:?}"
                );
                fs::write(registry.join(path), data).unwrap();
            }
        }
        Self::stage_cli(root, expected_sha256, out)
    }

    pub(super) fn start_entry(
        &self,
        scope: &Scope,
        port: u16,
        directory: &Path,
        protocol: &str,
        entry: &str,
        args: &[&str],
    ) -> Process {
        fs::create_dir(directory).unwrap();
        self.spawn_entry(scope, port, directory, protocol, entry, args)
    }

    pub(super) fn spawn_entry(
        &self,
        scope: &Scope,
        port: u16,
        directory: &Path,
        protocol: &str,
        entry: &str,
        args: &[&str],
    ) -> Process {
        Process(
            Command::new(&self.cli)
                .env_clear()
                .env("HOME", directory.join("home"))
                .env("GEWY_CONFIG_HOME", directory.join("config"))
                .env("GEWY_DATA_HOME", directory.join("data"))
                .env("GEWY_STATE_HOME", directory.join("state"))
                .env("GEWY_CACHE_HOME", directory.join("cache"))
                .env("GEWY_PROTOCOL_REGISTRY_ROOT", &self.registry)
                .current_dir(directory)
                .args([
                    "--protocol",
                    protocol,
                    "--entry",
                    entry,
                    "--json",
                    "--capture-cgroup",
                ])
                .arg(&scope.0)
                .args(["--capture-udp-port"])
                .arg(port.to_string())
                .args(["--capture-status"])
                .arg(directory.join("status.json"))
                .args(["--out"])
                .arg(directory.join("export.json"))
                .args(args)
                .stdin(Stdio::null())
                .stdout(fs::File::create(directory.join("stdout.log")).unwrap())
                .stderr(fs::File::create(directory.join("stderr.log")).unwrap())
                .spawn()
                .unwrap(),
        )
    }

    pub(super) fn checked_version(&self) -> String {
        let version = command_version(&self.cli, "--version");
        assert_eq!(version, concat!("gewyvern ", env!("CARGO_PKG_VERSION")));
        version
    }

    pub(super) fn start_observer_for(
        &self,
        command: &str,
        dir: &Path,
        scope: &Scope,
        port: u16,
        flags: &[&str],
        seconds: u32,
    ) -> Process {
        let log = dir.join("stderr");
        let mut capture = Process(
            Command::new(&self.cli)
                .args([command, "--capture-cgroup"])
                .arg(&scope.0)
                .args(flags)
                .args([
                    "--capture-tcp-port",
                    &port.to_string(),
                    "--capture-seconds",
                    &seconds.to_string(),
                    "--json",
                ])
                .stderr(fs::File::create(&log).unwrap())
                .stdout(fs::File::create(dir.join("report.json")).unwrap())
                .spawn()
                .unwrap(),
        );
        until(|| {
            let msg = fs::read_to_string(&log).unwrap();
            assert!(capture.0.try_wait().unwrap().is_none(), "{msg}");
            msg.contains(&format!("{command}: ready"))
        });
        capture
    }
}
