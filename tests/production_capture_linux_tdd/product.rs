//! One pinned CLI for both UDP entry points and scoped TCP observers.
use super::http_status::until;
use super::*;
use gewyvern::protocol_profiles::ProtocolCatalogSnapshot;
use std::ffi::OsStr;

// Pin the checkout used to build the harness, even on a separate Linux host.
const DNS_UDP_FILES: [(&str, &[u8]); 2] = [
    (
        "gewy.pkg",
        include_bytes!("../../protocols/dns/udp/gewy.pkg"),
    ),
    (
        "main.gewy",
        include_bytes!("../../protocols/dns/udp/main.gewy"),
    ),
];

pub(super) fn command_version(command: &Path, arg: &str) -> String {
    let result = Command::new(command).env_clear().arg(arg).output().unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

// Keep the executable and protocol registry together even for extracted packages.
pub(super) struct CaptureProduct {
    pub(super) cli: PathBuf,
    pub(super) registry: PathBuf,
    installed_sha256: Option<String>,
}

impl CaptureProduct {
    pub(super) fn workspace() -> Self {
        Self {
            cli: env!("CARGO_BIN_EXE_gewyvern").into(),
            registry: Path::new(env!("CARGO_MANIFEST_DIR")).join("protocols"),
            installed_sha256: None,
        }
    }

    fn select_service(pin: Option<&OsStr>) -> Result<Self, &'static str> {
        let Some(pin) = pin else {
            return Ok(Self::workspace());
        };
        let pin = pin
            .to_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .ok_or("GEWY_SERVICE_INSTALLED_SHA256 must be 64 lowercase hex digits")?;
        Ok(Self {
            cli: "/usr/bin/gewyvern".into(),
            registry: "/usr/share/gewyvern/protocols".into(),
            installed_sha256: Some(pin.to_owned()),
        })
    }

    pub(super) fn verify_installed(&self) {
        let Some(pin) = &self.installed_sha256 else {
            return;
        };
        let read = |path: &Path| {
            assert!(path.is_file(), "expected installed file: {path:?}");
            assert_eq!(path.canonicalize().unwrap(), path, "redirected file");
            fs::read(path).unwrap()
        };
        let digest = boundaries::hash(&read(&self.cli));
        assert_eq!(digest, *pin, "installed CLI drift");
        let entry = self.registry.join("dns/udp");
        for (name, expected) in DNS_UDP_FILES {
            let path = entry.join(name);
            assert!(read(&path) == expected, "installed DSL drift: {path:?}");
        }
        // Discovery can otherwise skip a broken registry or select a different package.
        let catalog = ProtocolCatalogSnapshot::discover_in(&self.registry)
            .expect("invalid installed registry");
        let profile = catalog
            .resolve_protocol_profile("dns", Some("udp"))
            .unwrap();
        assert_eq!(Path::new(&profile.dsl_path), entry);
    }

    pub(super) fn prepare_service(out: &Path) -> Self {
        let pin = std::env::var_os("GEWY_SERVICE_INSTALLED_SHA256");
        let product = Self::select_service(pin.as_deref()).unwrap();
        product.verify_installed();
        let (mode, digest) = match &product.installed_sha256 {
            Some(pin) => ("installed", pin.clone()),
            None => (
                "workspace",
                boundaries::hash(&fs::read(&product.cli).unwrap()),
            ),
        };
        let evidence = json!({
            "mode": mode, "version": product.checked_version(),
            "cli": product.cli, "cli_sha256": digest,
            "registry": product.registry, "entry": "dns/udp"
        });
        fs::create_dir(out).unwrap();
        let data = serde_json::to_vec_pretty(&evidence).unwrap();
        fs::write(out.join("product.json"), data).unwrap();
        product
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
            installed_sha256: None,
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
        // Recheck before every case, same-scope contender and same-path restart.
        self.verify_installed();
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

#[test]
fn service_selection_only_defaults_when_absent() {
    use std::os::unix::ffi::OsStrExt;

    let workspace = CaptureProduct::select_service(None).unwrap();
    assert_eq!(workspace.cli, CaptureProduct::workspace().cli);
    assert!(workspace.installed_sha256.is_none());
    let pin = "0a".repeat(32);
    let installed = CaptureProduct::select_service(Some(OsStr::new(&pin))).unwrap();
    assert_eq!(installed.cli, Path::new("/usr/bin/gewyvern"));
    assert_eq!(
        installed.registry,
        Path::new("/usr/share/gewyvern/protocols")
    );
    assert_eq!(installed.installed_sha256.as_deref(), Some(pin.as_str()));
    for bad in [
        "",
        &pin[..63],
        &pin.to_uppercase(),
        &"g".repeat(64),
        &format!("{pin} "),
    ] {
        assert!(CaptureProduct::select_service(Some(OsStr::new(bad))).is_err());
    }
    assert!(CaptureProduct::select_service(Some(OsStr::from_bytes(&[0xff; 64]))).is_err());
}
