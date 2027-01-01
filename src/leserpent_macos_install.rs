use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use ring::digest::{Context, SHA256};
use serde::Serialize;
use silvortex_bounded_io::{
    open_bounded_regular_file, open_bounded_regular_file_allow_empty,
    read_bounded_utf8_regular_file,
};

use crate::native_binary::file_is_mach_o_arm64;

const APP_NAME: &str = "Leserpent.app";
const EXECUTABLE: &str = "Leserpent.Avalonia";
const DAEMON_EXECUTABLE: &str = "leserpentd";
const LESE_EXECUTABLE: &str = "leserpent-lese";
const GEWYVERN_EXECUTABLE: &str = "gewyvern";
const MAX_BUNDLE_FILES: usize = 256;
const MAX_BUNDLE_DIRECTORIES: usize = 512;
const MAX_BUNDLE_DEPTH: usize = 32;
const MAX_BUNDLE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_INFO_PLIST_BYTES: u64 = 1024 * 1024;
const MAX_RELEASES: usize = 64;
const INSTALL_LOCK_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallAction {
    Install,
    Rollback,
    Status,
}

#[derive(Debug)]
pub struct InstallOptions {
    pub action: InstallAction,
    pub app: Option<PathBuf>,
    pub root: PathBuf,
    pub launcher: PathBuf,
    pub keep_releases: usize,
}

impl InstallOptions {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = args.peekable();
        let action = match args.next().as_deref() {
            Some("install") => InstallAction::Install,
            Some("rollback") => InstallAction::Rollback,
            Some("status") => InstallAction::Status,
            Some("--help" | "-h") | None => return Err(usage().to_string()),
            Some(value) => return Err(format!("unknown action `{value}`\n{}", usage())),
        };
        let home = env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                "HOME is required unless --root and --launcher are supplied".to_string()
            })?;
        let mut app = None;
        let mut root = home.join("Library/Application Support/Leserpent/Installer");
        let mut launcher = home.join("Applications").join(APP_NAME);
        let mut keep_releases = 3usize;
        while let Some(argument) = args.next() {
            let value = args
                .next()
                .ok_or_else(|| format!("{argument} requires a value"))?;
            match argument.as_str() {
                "--app" => app = Some(PathBuf::from(value)),
                "--root" => root = PathBuf::from(value),
                "--launcher" => launcher = PathBuf::from(value),
                "--keep-releases" => {
                    keep_releases = value
                        .parse()
                        .map_err(|_| "--keep-releases must be an integer".to_string())?;
                }
                _ => return Err(format!("unknown option `{argument}`\n{}", usage())),
            }
        }
        if action == InstallAction::Install && app.is_none() {
            return Err("install requires --app".to_string());
        }
        if action != InstallAction::Install && app.is_some() {
            return Err("--app is valid only for install".to_string());
        }
        if !(2..=MAX_RELEASES).contains(&keep_releases) {
            return Err(format!(
                "--keep-releases must be between 2 and {MAX_RELEASES}"
            ));
        }
        if !root.is_absolute() || !launcher.is_absolute() {
            return Err("--root and --launcher must be absolute paths".to_string());
        }
        if !safe_absolute_path(&root) || !safe_absolute_path(&launcher) {
            return Err("--root and --launcher cannot contain parent traversal".to_string());
        }
        if launcher.file_name().and_then(|value| value.to_str()) != Some(APP_NAME) {
            return Err(format!("--launcher must end in {APP_NAME}"));
        }
        Ok(Self {
            action,
            app,
            root,
            launcher,
            keep_releases,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct InstallReport {
    action: &'static str,
    current: Option<String>,
    previous: Option<String>,
    launcher: String,
    result: &'static str,
}

impl InstallReport {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self)
            .unwrap_or_else(|_| "{\"error\":\"install_report_serialization_failed\"}".into())
    }
}

pub fn execute(options: &InstallOptions) -> Result<InstallReport, String> {
    if env::consts::OS != "macos" {
        return Err("this installer supports macOS only".to_string());
    }
    execute_on_supported_host(options)
}

fn execute_on_supported_host(options: &InstallOptions) -> Result<InstallReport, String> {
    let _install_lock = acquire_install_lock(options, INSTALL_LOCK_TIMEOUT)?;
    match options.action {
        InstallAction::Install => install(options)?,
        InstallAction::Rollback => rollback(options)?,
        InstallAction::Status => validate_status(options)?,
    }
    report(options)
}

fn acquire_install_lock(options: &InstallOptions, timeout: Duration) -> Result<File, String> {
    if options.action == InstallAction::Install {
        fs::create_dir_all(&options.root).map_err(|error| error.to_string())?;
    }
    require_directory(&options.root, "install root")?;
    let lock = File::open(&options.root)
        .map_err(|error| format!("failed to open Leserpent install lock: {error}"))?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| "Leserpent install lock timeout overflowed".to_string())?;

    loop {
        let result = match options.action {
            InstallAction::Status => lock.try_lock_shared(),
            InstallAction::Install | InstallAction::Rollback => lock.try_lock(),
        };
        match result {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(25)),
                );
            }
            Err(TryLockError::WouldBlock) => {
                return Err("timed out waiting for another Leserpent installation".to_string());
            }
            Err(TryLockError::Error(error)) => {
                return Err(format!("failed to lock Leserpent install root: {error}"));
            }
        }
    }
}

fn install(options: &InstallOptions) -> Result<(), String> {
    let source = options
        .app
        .as_deref()
        .ok_or_else(|| "install requires --app".to_string())?;
    let source = fs::canonicalize(source).map_err(|error| error.to_string())?;
    if source.starts_with(&options.root) {
        return Err("source application cannot be inside the install root".to_string());
    }
    let identity = validate_bundle(&source)?;
    fs::create_dir_all(options.root.join("releases")).map_err(|error| error.to_string())?;
    require_directory(&options.root, "install root")?;
    require_directory(&options.root.join("releases"), "release root")?;
    validate_launcher(options)?;
    let old_current = release_link(&options.root, "current")?;
    let old_previous = release_link(&options.root, "previous")?;
    if old_current.is_none() && old_previous.is_some() {
        return Err("installer state has previous without current".to_string());
    }
    let release_id = format!("{}-{}", identity.version, identity.native_payload_hash);
    let release_target = PathBuf::from("releases").join(&release_id);
    let release_dir = options.root.join(&release_target);
    let installed_app = release_dir.join(APP_NAME);
    if release_dir.exists() {
        let installed = validate_bundle(&installed_app)?;
        if installed != identity {
            return Err("existing release identity does not match its release id".to_string());
        }
    } else {
        let pending = options.root.join(format!(
            ".release-{release_id}.pending-{}",
            std::process::id()
        ));
        if pending.exists() {
            return Err("pending release path already exists".to_string());
        }
        fs::create_dir(&pending).map_err(|error| error.to_string())?;
        let copied = copy_bundle(&source, &pending.join(APP_NAME))
            .and_then(|_| validate_bundle(&pending.join(APP_NAME)).map(|_| ()))
            .and_then(|_| fs::rename(&pending, &release_dir).map_err(|error| error.to_string()));
        if let Err(error) = copied {
            let _ = fs::remove_dir_all(&pending);
            return Err(error);
        }
    }
    if old_current.as_ref() == Some(&release_target) {
        ensure_launcher(options)?;
        prune_releases(options)?;
        return Ok(());
    }

    if let Some(current) = &old_current {
        replace_link(&options.root, "previous", current)?;
    }
    if let Err(error) = replace_link(&options.root, "current", &release_target)
        .and_then(|_| ensure_launcher(options))
    {
        restore_link(&options.root, "current", old_current.as_deref());
        restore_link(&options.root, "previous", old_previous.as_deref());
        return Err(error);
    }
    prune_releases(options)
}

fn rollback(options: &InstallOptions) -> Result<(), String> {
    validate_launcher(options)?;
    let current = release_link(&options.root, "current")?
        .ok_or_else(|| "cannot rollback: current release link is missing".to_string())?;
    let previous = release_link(&options.root, "previous")?
        .ok_or_else(|| "cannot rollback: previous release link is missing".to_string())?;
    if current == previous {
        return Err("cannot rollback: current and previous releases are identical".to_string());
    }
    replace_link(&options.root, "previous", &current)?;
    if let Err(error) =
        replace_link(&options.root, "current", &previous).and_then(|_| ensure_launcher(options))
    {
        restore_link(&options.root, "current", Some(&current));
        restore_link(&options.root, "previous", Some(&previous));
        return Err(error);
    }
    Ok(())
}

fn report(options: &InstallOptions) -> Result<InstallReport, String> {
    let current = release_link(&options.root, "current")?;
    let previous = release_link(&options.root, "previous")?;
    Ok(InstallReport {
        action: match options.action {
            InstallAction::Install => "install",
            InstallAction::Rollback => "rollback",
            InstallAction::Status => "status",
        },
        current: current.map(|path| path.to_string_lossy().into_owned()),
        previous: previous.map(|path| path.to_string_lossy().into_owned()),
        launcher: options.launcher.display().to_string(),
        result: "passed",
    })
}

#[derive(Debug, PartialEq, Eq)]
struct BundleIdentity {
    version: String,
    native_payload_hash: String,
    has_gewyvern: bool,
}

fn validate_bundle(app: &Path) -> Result<BundleIdentity, String> {
    let (identity, daemon_available) = inspect_bundle_identity(app)?;
    if !daemon_available {
        return Err("local orchestra daemon is unavailable".to_string());
    }
    Ok(identity)
}

fn inspect_bundle_identity(app: &Path) -> Result<(BundleIdentity, bool), String> {
    require_directory(app, "application bundle")?;
    let (files, bytes) = inspect_tree(app)?;
    if files == 0 || files > MAX_BUNDLE_FILES || bytes > MAX_BUNDLE_BYTES {
        return Err("application bundle exceeds its file or byte limit".to_string());
    }
    let (native_payloads, daemon_available) = validate_native_payloads(app)?;
    require_file(
        &app.join("Contents/Resources/leserpent.icns"),
        "application icon",
    )?;
    let plist =
        read_bounded_utf8_regular_file(&app.join("Contents/Info.plist"), MAX_INFO_PLIST_BYTES)
            .map_err(|error| format!("Info.plist is unavailable: {error}"))?;
    if plist_string(&plist, "CFBundleIdentifier")? != "org.gewyvern.leserpent" {
        return Err("Info.plist bundle identifier is invalid".to_string());
    }
    if plist_string(&plist, "CFBundleExecutable")? != EXECUTABLE {
        return Err("Info.plist executable is invalid".to_string());
    }
    let version = plist_string(&plist, "CFBundleShortVersionString")?;
    if plist_string(&plist, "CFBundleVersion")? != version || !safe_version(&version) {
        return Err("Info.plist versions are invalid or inconsistent".to_string());
    }
    let mut digest = Context::new(&SHA256);
    let mut hashed_bytes = 0_u64;
    let mut has_gewyvern = false;
    for path in native_payloads {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| "native payload name is invalid".to_string())?;
        has_gewyvern |= name == GEWYVERN_EXECUTABLE;
        let remaining = MAX_BUNDLE_BYTES
            .checked_sub(hashed_bytes)
            .filter(|remaining| *remaining > 0)
            .ok_or_else(|| "native payloads exceed the bundle byte limit".to_string())?;
        let mut payload = open_bounded_regular_file(&path, remaining)
            .map_err(|error| format!("failed to open native payload: {error}"))?;
        let expected_bytes = payload
            .metadata()
            .map_err(|error| format!("failed to inspect native payload: {error}"))?
            .len();
        digest.update(&(name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update(&expected_bytes.to_le_bytes());
        let copied = update_digest_from_reader(&mut digest, &mut payload)
            .map_err(|error| format!("failed to hash native payload: {error}"))?;
        if copied != expected_bytes {
            return Err("native payload changed while its identity was calculated".to_string());
        }
        hashed_bytes = hashed_bytes
            .checked_add(copied)
            .filter(|bytes| *bytes <= MAX_BUNDLE_BYTES)
            .ok_or_else(|| "native payloads exceed the bundle byte limit".to_string())?;
    }
    let hash = digest.finish();
    let native_payload_hash = hash
        .as_ref()
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((
        BundleIdentity {
            version,
            native_payload_hash,
            has_gewyvern,
        },
        daemon_available,
    ))
}

fn validate_native_payloads(app: &Path) -> Result<(Vec<PathBuf>, bool), String> {
    let directory = app.join("Contents/MacOS");
    require_directory(&directory, "native payload directory")?;
    let mut payloads = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let (label, executable) = match name.to_str() {
            Some(EXECUTABLE) => ("application executable", true),
            Some(DAEMON_EXECUTABLE) => ("local orchestra daemon", true),
            Some(LESE_EXECUTABLE) => ("Lese evaluator", true),
            Some(GEWYVERN_EXECUTABLE) => ("Gewyvern reader", true),
            _ if path.extension().is_some_and(|value| value == "dylib") => {
                ("native library", false)
            }
            _ => {
                return Err(format!(
                    "application bundle contains an unsupported native payload: {}",
                    path.display()
                ));
            }
        };
        require_file(&path, label)?;
        if !file_is_mach_o_arm64(&path)
            .map_err(|error| format!("failed to inspect {label}: {error}"))?
        {
            return Err(format!("{label} is not an arm64 Mach-O"));
        }
        if executable {
            require_executable(&path, label)?;
        }
        payloads.push(path);
    }
    if !payloads
        .iter()
        .any(|path| path.file_name().is_some_and(|value| value == EXECUTABLE))
    {
        return Err("application executable is unavailable".to_string());
    }
    let daemon_available = payloads.iter().any(|path| {
        path.file_name()
            .is_some_and(|value| value == DAEMON_EXECUTABLE)
    });
    payloads.sort();
    Ok((payloads, daemon_available))
}

fn inspect_tree(root: &Path) -> Result<(usize, u64), String> {
    let mut directories = vec![(root.to_path_buf(), 0_usize)];
    let mut directory_count = 1_usize;
    let mut files = 0usize;
    let mut bytes = 0u64;
    while let Some((directory, depth)) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink() {
                return Err(format!(
                    "application bundle contains a symbolic link: {}",
                    entry.path().display()
                ));
            }
            if metadata.is_dir() {
                let next_depth = depth
                    .checked_add(1)
                    .ok_or_else(|| "application bundle directory depth overflowed".to_string())?;
                if next_depth > MAX_BUNDLE_DEPTH {
                    return Err("application bundle exceeds its directory depth limit".to_string());
                }
                directory_count = directory_count
                    .checked_add(1)
                    .ok_or_else(|| "application bundle directory count overflowed".to_string())?;
                if directory_count > MAX_BUNDLE_DIRECTORIES {
                    return Err("application bundle exceeds its directory limit".to_string());
                }
                directories.push((entry.path(), next_depth));
            } else if metadata.is_file() {
                files += 1;
                bytes = bytes
                    .checked_add(metadata.len())
                    .ok_or_else(|| "application bundle byte count overflowed".to_string())?;
            } else {
                return Err("application bundle contains a special file".to_string());
            }
            if files > MAX_BUNDLE_FILES || bytes > MAX_BUNDLE_BYTES {
                return Err("application bundle exceeds its file or byte limit".to_string());
            }
        }
    }
    Ok((files, bytes))
}

fn copy_bundle(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir(destination).map_err(|error| error.to_string())?;
    let mut directories = vec![(source.to_path_buf(), destination.to_path_buf(), 0_usize)];
    let mut directory_count = 1_usize;
    let mut file_count = 0_usize;
    let mut copied_bytes = 0_u64;
    while let Some((source_directory, destination_directory, depth)) = directories.pop() {
        for entry in fs::read_dir(&source_directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let source_path = entry.path();
            let destination_path = destination_directory.join(entry.file_name());
            let metadata = fs::symlink_metadata(&source_path).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink() {
                return Err("application bundle changed to contain a symbolic link".to_string());
            }
            if metadata.is_dir() {
                let next_depth = depth
                    .checked_add(1)
                    .ok_or_else(|| "application bundle directory depth overflowed".to_string())?;
                if next_depth > MAX_BUNDLE_DEPTH {
                    return Err("application bundle exceeds its directory depth limit".to_string());
                }
                directory_count = directory_count
                    .checked_add(1)
                    .ok_or_else(|| "application bundle directory count overflowed".to_string())?;
                if directory_count > MAX_BUNDLE_DIRECTORIES {
                    return Err("application bundle exceeds its directory limit".to_string());
                }
                fs::create_dir(&destination_path).map_err(|error| error.to_string())?;
                directories.push((source_path, destination_path, next_depth));
            } else if metadata.is_file() {
                file_count = file_count
                    .checked_add(1)
                    .ok_or_else(|| "application bundle file count overflowed".to_string())?;
                if file_count > MAX_BUNDLE_FILES {
                    return Err("application bundle exceeds its file limit".to_string());
                }
                let remaining = MAX_BUNDLE_BYTES
                    .checked_sub(copied_bytes)
                    .filter(|remaining| *remaining > 0)
                    .ok_or_else(|| "application bundle exceeds its byte limit".to_string())?;
                let copied = copy_bounded_bundle_file(&source_path, &destination_path, remaining)?;
                copied_bytes = copied_bytes
                    .checked_add(copied)
                    .filter(|bytes| *bytes <= MAX_BUNDLE_BYTES)
                    .ok_or_else(|| "application bundle exceeds its byte limit".to_string())?;
            } else {
                return Err("application bundle changed during copy".to_string());
            }
        }
    }
    Ok(())
}

fn copy_bounded_bundle_file(
    source: &Path,
    destination: &Path,
    max_bytes: u64,
) -> Result<u64, String> {
    let mut input = open_bounded_regular_file_allow_empty(source, max_bytes)
        .map_err(|error| format!("failed to securely open bundle file: {error}"))?;
    let metadata = input.metadata().map_err(|error| error.to_string())?;
    let expected_bytes = metadata.len();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| error.to_string())?;
    let result = (|| {
        sanitize_permissions(&output, &metadata)?;
        let copied = io::copy(&mut input, &mut output).map_err(|error| error.to_string())?;
        if copied != expected_bytes {
            return Err("application bundle file changed during copy".to_string());
        }
        output.sync_all().map_err(|error| error.to_string())?;
        Ok(copied)
    })();
    if result.is_err() {
        drop(output);
        let _ = fs::remove_file(destination);
    }
    result
}

#[cfg(unix)]
fn sanitize_permissions(file: &File, source: &fs::Metadata) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let mode = source.permissions().mode() & !0o022;
    file.set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn sanitize_permissions(_file: &File, _source: &fs::Metadata) -> Result<(), String> {
    Ok(())
}

fn release_link(root: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let link = root.join(name);
    let metadata = match fs::symlink_metadata(&link) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if !metadata.file_type().is_symlink() {
        return Err(format!("{name} release link is not a symbolic link"));
    }
    let target = fs::read_link(&link).map_err(|error| error.to_string())?;
    let parts = target.components().collect::<Vec<_>>();
    if parts.len() != 2
        || parts[0] != Component::Normal("releases".as_ref())
        || !matches!(parts[1], Component::Normal(value) if safe_release_id(value.to_string_lossy().as_ref()))
        || !root.join(&target).is_dir()
    {
        return Err(format!("{name} release link is missing or unsafe"));
    }
    let app = root.join(&target).join(APP_NAME);
    let (identity, daemon_available) = inspect_bundle_identity(&app)?;
    let expected_id = format!("{}-{}", identity.version, identity.native_payload_hash);
    let legacy_id = legacy_release_id(&app, &identity)?;
    let actual_id = target.file_name().and_then(|value| value.to_str());
    let current_identity_matches = daemon_available && actual_id == Some(expected_id.as_str());
    // A main-executable-only legacy ID cannot identify a bundle with the reader.
    let legacy_identity_matches = !identity.has_gewyvern
        && legacy_release_version(&identity.version)
        && actual_id == Some(legacy_id.as_str());
    if !current_identity_matches && !legacy_identity_matches {
        return Err(format!(
            "{name} release identity does not match its directory"
        ));
    }
    Ok(Some(target))
}

fn legacy_release_id(app: &Path, identity: &BundleIdentity) -> Result<String, String> {
    let executable_path = app.join("Contents/MacOS").join(EXECUTABLE);
    let mut executable = open_bounded_regular_file(&executable_path, MAX_BUNDLE_BYTES)
        .map_err(|error| error.to_string())?;
    let expected_bytes = executable
        .metadata()
        .map_err(|error| error.to_string())?
        .len();
    let mut digest = Context::new(&SHA256);
    let copied = update_digest_from_reader(&mut digest, &mut executable)
        .map_err(|error| error.to_string())?;
    if copied != expected_bytes {
        return Err("legacy executable changed while its identity was calculated".to_string());
    }
    let hash = digest.finish();
    let legacy_hash: String = hash
        .as_ref()
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("{}-{legacy_hash}", identity.version))
}

fn legacy_release_version(version: &str) -> bool {
    let mut segments = version
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_default();
    if segments.is_empty() || segments.len() > 3 {
        return false;
    }
    segments.resize(3, 0);
    (segments[0], segments[1], segments[2]) <= (1, 5, 1)
}

#[cfg(unix)]
fn replace_link(root: &Path, name: &str, target: &Path) -> Result<(), String> {
    use std::os::unix::fs::symlink;

    let pending = root.join(format!(".{name}.pending-{}", std::process::id()));
    if fs::symlink_metadata(&pending).is_ok() {
        return Err(format!("pending {name} link already exists"));
    }
    symlink(target, &pending).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&pending, root.join(name)) {
        let _ = fs::remove_file(&pending);
        return Err(error.to_string());
    }
    Ok(())
}

#[cfg(not(unix))]
fn replace_link(_root: &Path, _name: &str, _target: &Path) -> Result<(), String> {
    Err("symbolic-link installation requires Unix".to_string())
}

fn restore_link(root: &Path, name: &str, target: Option<&Path>) {
    if let Some(target) = target {
        let _ = replace_link(root, name, target);
    } else if fs::symlink_metadata(root.join(name))
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        let _ = fs::remove_file(root.join(name));
    }
}

fn validate_launcher(options: &InstallOptions) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(&options.launcher) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    if !metadata.file_type().is_symlink() {
        return Err("launcher exists and is not a managed symbolic link".to_string());
    }
    let expected = options.root.join("current").join(APP_NAME);
    if fs::read_link(&options.launcher).map_err(|error| error.to_string())? != expected {
        return Err("launcher symbolic link has an unexpected target".to_string());
    }
    Ok(())
}

fn validate_status(options: &InstallOptions) -> Result<(), String> {
    release_link(&options.root, "current")?
        .ok_or_else(|| "current release link is missing".to_string())?;
    validate_launcher(options)?;
    if !options.launcher.is_symlink() {
        return Err("managed application launcher is missing".to_string());
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_launcher(options: &InstallOptions) -> Result<(), String> {
    use std::os::unix::fs::symlink;

    validate_launcher(options)?;
    let parent = options
        .launcher
        .parent()
        .ok_or_else(|| "launcher has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let expected = options.root.join("current").join(APP_NAME);
    if options.launcher.is_symlink() {
        return Ok(());
    }
    let pending = parent.join(format!(".Leserpent.app.pending-{}", std::process::id()));
    symlink(expected, &pending).map_err(|error| error.to_string())?;
    fs::rename(&pending, &options.launcher).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn ensure_launcher(_options: &InstallOptions) -> Result<(), String> {
    Err("application launcher requires Unix".to_string())
}

fn prune_releases(options: &InstallOptions) -> Result<(), String> {
    let current = release_link(&options.root, "current")?;
    let previous = release_link(&options.root, "previous")?;
    let protected = [current, previous]
        .into_iter()
        .flatten()
        .filter_map(|path| path.file_name().map(|value| value.to_owned()))
        .collect::<BTreeSet<_>>();
    let releases = options.root.join("releases");
    let mut entries = Vec::new();
    for entry in fs::read_dir(&releases).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        if !safe_release_id(name.to_string_lossy().as_ref()) {
            return Err("release directory contains an unsafe name".to_string());
        }
        require_directory(&path, "retained release")?;
        let modified = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map_err(|error| error.to_string())?;
        entries.push((modified, path));
    }
    entries.sort_by(|left, right| right.cmp(left));
    for (_, path) in entries.into_iter().skip(options.keep_releases) {
        if path
            .file_name()
            .is_some_and(|name| !protected.contains(name))
        {
            fs::remove_dir_all(path).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn plist_string(plist: &str, key: &str) -> Result<String, String> {
    let marker = format!("<key>{key}</key>");
    if plist.matches(&marker).count() != 1 {
        return Err(format!("Info.plist must contain exactly one {key}"));
    }
    let value = plist
        .split_once(&marker)
        .map(|(_, rest)| rest.trim_start())
        .and_then(|rest| rest.strip_prefix("<string>"))
        .and_then(|rest| rest.split_once("</string>").map(|(value, _)| value))
        .ok_or_else(|| format!("Info.plist {key} must be a string"))?;
    if value.contains('<') || value.contains('>') || value.is_empty() {
        return Err(format!("Info.plist {key} contains invalid markup"));
    }
    Ok(value.to_string())
}

fn safe_version(version: &str) -> bool {
    if version.len() > 64 {
        return false;
    }
    let mut count = 0_usize;
    for segment in version.split('.') {
        count += 1;
        if count > 3 || segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
    }
    count > 0
}

fn safe_release_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn update_digest_from_reader(digest: &mut Context, reader: &mut impl Read) -> io::Result<u64> {
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(total);
        }
        digest.update(&buffer[..read]);
        total = total
            .checked_add(read as u64)
            .ok_or_else(|| io::Error::other("digest byte count overflowed"))?;
    }
}

fn safe_absolute_path(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::RootDir | Component::Normal(_)))
}

fn require_directory(path: &Path, label: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("{label} {} is unavailable: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{label} must be a non-symlink directory"));
    }
    Ok(())
}

fn require_file(path: &Path, label: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("{label} {} is unavailable: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{label} must be a regular non-symlink file"));
    }
    Ok(())
}

#[cfg(unix)]
fn require_executable(path: &Path, label: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    if fs::metadata(path)
        .map_err(|error| format!("failed to inspect {label} permissions: {error}"))?
        .permissions()
        .mode()
        & 0o111
        == 0
    {
        return Err(format!("{label} is not executable"));
    }
    Ok(())
}

#[cfg(not(unix))]
fn require_executable(_path: &Path, _label: &str) -> Result<(), String> {
    Ok(())
}

fn usage() -> &'static str {
    "usage:\n  gewyvern_leserpent_install install --app Leserpent.app [--root DIR] [--launcher PATH] [--keep-releases N]\n  gewyvern_leserpent_install rollback [--root DIR] [--launcher PATH]\n  gewyvern_leserpent_install status [--root DIR] [--launcher PATH]"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const LOCK_HANDOFF_TIMEOUT: Duration = Duration::from_secs(2);

    fn fixture_root(label: &str) -> PathBuf {
        env::temp_dir().join(format!(
            "leserpent-macos-install-{label}-{}",
            std::process::id()
        ))
    }

    fn fixture_app(path: &Path, version: &str, marker: u8) {
        let executable_dir = path.join("Contents/MacOS");
        fs::create_dir_all(&executable_dir).unwrap();
        fs::create_dir_all(path.join("Contents/Resources")).unwrap();
        let mut executable = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01".to_vec();
        executable.push(marker);
        let executable_path = executable_dir.join(EXECUTABLE);
        fs::write(&executable_path, executable).unwrap();
        fs::set_permissions(&executable_path, fs::Permissions::from_mode(0o755)).unwrap();
        let mut daemon = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01daemon".to_vec();
        daemon.push(marker);
        let daemon_path = executable_dir.join(DAEMON_EXECUTABLE);
        fs::write(&daemon_path, daemon).unwrap();
        fs::set_permissions(&daemon_path, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(path.join("Contents/Resources/leserpent.icns"), b"icon").unwrap();
        fs::write(
            path.join("Contents/Info.plist"),
            format!(
                "<plist><dict><key>CFBundleIdentifier</key><string>org.gewyvern.leserpent</string><key>CFBundleExecutable</key><string>{EXECUTABLE}</string><key>CFBundleShortVersionString</key><string>{version}</string><key>CFBundleVersion</key><string>{version}</string></dict></plist>"
            ),
        )
        .unwrap();
    }

    fn options(root: &Path, app: Option<PathBuf>, action: InstallAction) -> InstallOptions {
        InstallOptions {
            action,
            app,
            root: root.join("data/Installer"),
            launcher: root.join("Applications/Leserpent.app"),
            keep_releases: 3,
        }
    }

    #[test]
    fn install_upgrade_and_rollback_preserve_external_state() {
        let root = fixture_root("roundtrip");
        let first = root.join("first.app");
        let second = root.join("second.app");
        fixture_app(&first, "1.4.0", 1);
        fixture_app(&second, "1.4.1", 2);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("data/profile.json"), b"preserved").unwrap();

        execute_on_supported_host(&options(&root, Some(first), InstallAction::Install)).unwrap();
        let first_target = release_link(&root.join("data/Installer"), "current")
            .unwrap()
            .unwrap();
        execute_on_supported_host(&options(&root, Some(second), InstallAction::Install)).unwrap();
        let second_target = release_link(&root.join("data/Installer"), "current")
            .unwrap()
            .unwrap();
        assert_ne!(first_target, second_target);
        assert_eq!(
            release_link(&root.join("data/Installer"), "previous").unwrap(),
            Some(first_target.clone())
        );
        execute_on_supported_host(&options(&root, None, InstallAction::Rollback)).unwrap();
        assert_eq!(
            release_link(&root.join("data/Installer"), "current").unwrap(),
            Some(first_target)
        );
        assert_eq!(
            fs::read(root.join("data/profile.json")).unwrap(),
            b"preserved"
        );
        assert!(root.join("Applications/Leserpent.app").is_symlink());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn install_lock_is_target_scoped_bounded_and_status_aware() {
        let root = fixture_root("install-lock");
        let other_root = fixture_root("other-install-lock");
        let install = options(&root, Some(root.join("source.app")), InstallAction::Install);
        let status = options(&root, None, InstallAction::Status);
        let other = options(
            &other_root,
            Some(other_root.join("source.app")),
            InstallAction::Install,
        );

        let held = acquire_install_lock(&install, Duration::ZERO).unwrap();
        let inherited_writer = held.try_clone().unwrap();
        let error = acquire_install_lock(&status, Duration::from_millis(30)).unwrap_err();
        assert!(error.contains("timed out waiting for another Leserpent installation"));
        let independent = acquire_install_lock(&other, Duration::ZERO).unwrap();
        drop(independent);
        drop(held);

        // A concurrent fork may retain the descriptor until exec closes it. Model that
        // handoff explicitly instead of assuming zero-latency close visibility.
        let writer_release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(inherited_writer);
        });
        let first_reader = acquire_install_lock(&status, LOCK_HANDOFF_TIMEOUT).unwrap();
        writer_release.join().unwrap();
        let second_reader = acquire_install_lock(&status, Duration::ZERO).unwrap();
        let inherited_reader = first_reader.try_clone().unwrap();
        drop(second_reader);
        drop(first_reader);
        let reader_release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(inherited_reader);
        });
        let writer = acquire_install_lock(&install, LOCK_HANDOFF_TIMEOUT).unwrap();
        reader_release.join().unwrap();
        drop(writer);

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(other_root).unwrap();
    }

    #[test]
    fn rejects_unsafe_release_and_bundle_links() {
        let root = fixture_root("unsafe");
        let app = root.join("source.app");
        fixture_app(&app, "1.4.0", 1);
        symlink("/tmp", app.join("Contents/Resources/escape")).unwrap();
        assert!(
            execute_on_supported_host(&options(&root, Some(app), InstallAction::Install))
                .unwrap_err()
                .contains("symbolic link")
        );

        let install_root = root.join("data/Installer");
        fs::create_dir_all(&install_root).unwrap();
        symlink("../../outside", install_root.join("current")).unwrap();
        assert!(
            release_link(&install_root, "current")
                .unwrap_err()
                .contains("unsafe")
        );
        fs::remove_file(install_root.join("current")).unwrap();
        fs::create_dir(install_root.join("releases")).unwrap();
        symlink("/tmp", install_root.join("releases/unsafe-release")).unwrap();
        assert!(
            prune_releases(&options(&root, None, InstallAction::Status))
                .unwrap_err()
                .contains("non-symlink")
        );
        fs::remove_file(install_root.join("releases/unsafe-release")).unwrap();
        fixture_app(
            &install_root.join("releases/wrong-release/Leserpent.app"),
            "1.4.0",
            1,
        );
        symlink("releases/wrong-release", install_root.join("current")).unwrap();
        assert!(
            release_link(&install_root, "current")
                .unwrap_err()
                .contains("identity")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn accepts_the_bounded_legacy_executable_hash_release_identity() {
        let root = fixture_root("legacy-release-identity");
        let install_root = root.join("data/Installer");
        let staging_app = root.join("staging.app");
        fixture_app(&staging_app, "1.5.1", 7);
        let identity = validate_bundle(&staging_app).unwrap();
        let legacy_id = legacy_release_id(&staging_app, &identity).unwrap();
        let release_target = PathBuf::from("releases").join(&legacy_id);
        let installed_app = install_root.join(&release_target).join(APP_NAME);
        fs::create_dir_all(installed_app.parent().unwrap()).unwrap();
        fs::rename(&staging_app, &installed_app).unwrap();
        symlink(&release_target, install_root.join("current")).unwrap();

        assert_eq!(
            release_link(&install_root, "current").unwrap(),
            Some(release_target)
        );
        let macos = installed_app.join("Contents/MacOS");
        fs::copy(macos.join(DAEMON_EXECUTABLE), macos.join("gewyvern")).unwrap();
        validate_bundle(&installed_app).unwrap();
        assert!(
            release_link(&install_root, "current")
                .unwrap_err()
                .contains("identity")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn accepts_a_daemonless_legacy_release_but_rejects_future_versions() {
        let root = fixture_root("daemonless-legacy-release");
        let install_root = root.join("data/Installer");
        let staging_app = root.join("staging.app");
        fixture_app(&staging_app, "1.5.0", 8);
        fs::remove_file(staging_app.join("Contents/MacOS").join(DAEMON_EXECUTABLE)).unwrap();
        let (identity, daemon_available) = inspect_bundle_identity(&staging_app).unwrap();
        assert!(!daemon_available);
        let legacy_id = legacy_release_id(&staging_app, &identity).unwrap();
        let release_target = PathBuf::from("releases").join(&legacy_id);
        let installed_app = install_root.join(&release_target).join(APP_NAME);
        fs::create_dir_all(installed_app.parent().unwrap()).unwrap();
        fs::rename(&staging_app, &installed_app).unwrap();
        symlink(&release_target, install_root.join("current")).unwrap();
        assert_eq!(
            release_link(&install_root, "current").unwrap(),
            Some(release_target)
        );
        fs::remove_dir_all(root).unwrap();

        let future_root = fixture_root("daemonless-future-release");
        let future_install_root = future_root.join("data/Installer");
        let future_app = future_root.join("staging.app");
        fixture_app(&future_app, "1.5.2", 9);
        fs::remove_file(future_app.join("Contents/MacOS").join(DAEMON_EXECUTABLE)).unwrap();
        let (identity, _) = inspect_bundle_identity(&future_app).unwrap();
        let legacy_id = legacy_release_id(&future_app, &identity).unwrap();
        let release_target = PathBuf::from("releases").join(&legacy_id);
        let installed_app = future_install_root.join(&release_target).join(APP_NAME);
        fs::create_dir_all(installed_app.parent().unwrap()).unwrap();
        fs::rename(&future_app, &installed_app).unwrap();
        symlink(&release_target, future_install_root.join("current")).unwrap();
        assert!(
            release_link(&future_install_root, "current")
                .unwrap_err()
                .contains("identity")
        );
        fs::remove_dir_all(future_root).unwrap();
    }

    #[test]
    fn options_are_bounded_and_action_specific() {
        assert!(
            InstallOptions::parse(
                [
                    "install",
                    "--app",
                    "/tmp/Leserpent.app",
                    "--keep-releases",
                    "1"
                ]
                .into_iter()
                .map(str::to_string)
            )
            .is_err()
        );
        assert!(
            InstallOptions::parse(
                [
                    "install",
                    "--app",
                    "/tmp/Leserpent.app",
                    "--keep-releases",
                    "65",
                ]
                .into_iter()
                .map(str::to_string)
            )
            .is_err()
        );
        assert!(
            InstallOptions::parse(
                ["rollback", "--app", "/tmp/Leserpent.app"]
                    .into_iter()
                    .map(str::to_string)
            )
            .is_err()
        );

        let root = fixture_root("missing-install-app");
        assert_eq!(
            install(&options(&root, None, InstallAction::Install)),
            Err("install requires --app".to_string())
        );
    }

    #[test]
    fn bundle_identity_requires_and_binds_executable_daemon() {
        let root = fixture_root("daemon-identity");
        let app = root.join("source.app");
        fixture_app(&app, "1.4.0", 1);
        let first = validate_bundle(&app).unwrap();

        fs::write(
            app.join("Contents/MacOS").join(DAEMON_EXECUTABLE),
            b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01changed-daemon",
        )
        .unwrap();
        fs::set_permissions(
            app.join("Contents/MacOS").join(DAEMON_EXECUTABLE),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let second = validate_bundle(&app).unwrap();
        assert_ne!(first.native_payload_hash, second.native_payload_hash);

        let lese = app.join("Contents/MacOS").join(LESE_EXECUTABLE);
        fs::copy(app.join("Contents/MacOS").join(DAEMON_EXECUTABLE), &lese).unwrap();
        let third = validate_bundle(&app).unwrap();
        assert_ne!(second.native_payload_hash, third.native_payload_hash);
        fs::set_permissions(&lese, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            validate_bundle(&app)
                .unwrap_err()
                .contains("Lese evaluator")
        );
        fs::set_permissions(&lese, fs::Permissions::from_mode(0o755)).unwrap();

        fs::remove_file(app.join("Contents/MacOS").join(DAEMON_EXECUTABLE)).unwrap();
        assert!(validate_bundle(&app).unwrap_err().contains("daemon"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundle_identity_binds_the_optional_gewyvern_reader() {
        let root = fixture_root("gewyvern-identity");
        let app = root.join("source.app");
        fixture_app(&app, env!("CARGO_PKG_VERSION"), 1);
        let macos = app.join("Contents/MacOS");
        let reader = macos.join("gewyvern");
        let baseline = validate_bundle(&app).unwrap();
        let (files, bytes) = inspect_tree(&app).unwrap();
        let first = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01reader1";
        fs::write(&reader, first).unwrap();
        fs::set_permissions(&reader, fs::Permissions::from_mode(0o755)).unwrap();
        let with_reader = validate_bundle(&app).unwrap();
        assert_ne!(
            baseline.native_payload_hash,
            with_reader.native_payload_hash
        );
        assert_eq!(
            inspect_tree(&app).unwrap(),
            (files + 1, bytes + first.len() as u64)
        );

        fs::write(&reader, b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01reader2").unwrap();
        let changed = validate_bundle(&app).unwrap();
        assert_ne!(with_reader.native_payload_hash, changed.native_payload_hash);
        fs::remove_file(&reader).unwrap();
        assert_eq!(validate_bundle(&app).unwrap(), baseline);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn installer_rejects_invalid_gewyvern_readers_and_still_requires_the_daemon() {
        let root = fixture_root("gewyvern-invalid");
        let app = root.join("source.app");
        fixture_app(&app, env!("CARGO_PKG_VERSION"), 1);
        let macos = app.join("Contents/MacOS");
        let reader = macos.join("gewyvern");
        let daemon = macos.join(DAEMON_EXECUTABLE);
        symlink(&daemon, &reader).unwrap();
        assert!(validate_bundle(&app).unwrap_err().contains("symbolic link"));
        fs::remove_file(&reader).unwrap();
        fs::write(&reader, b"\xcf\xfa\xed\xfe\x07\x00\x00\x01").unwrap();
        fs::set_permissions(&reader, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(validate_bundle(&app).unwrap_err().contains("arm64 Mach-O"));
        fs::copy(&daemon, &reader).unwrap();
        fs::set_permissions(&reader, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            validate_bundle(&app)
                .unwrap_err()
                .contains("not executable")
        );
        fs::set_permissions(&reader, fs::Permissions::from_mode(0o755)).unwrap();
        let alias = macos.join("gewyvern.old");
        fs::rename(&reader, &alias).unwrap();
        assert!(validate_bundle(&app).unwrap_err().contains("unsupported"));
        fs::rename(&alias, &reader).unwrap();
        fs::remove_file(daemon).unwrap();
        assert!(validate_bundle(&app).unwrap_err().contains("daemon"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundle_scan_rejects_excessive_directory_depth() {
        let root = fixture_root("bundle-depth");
        let mut directory = root.join("source.app");
        fs::create_dir_all(&directory).unwrap();
        for index in 0..=MAX_BUNDLE_DEPTH {
            directory = directory.join(format!("level-{index}"));
        }
        fs::create_dir_all(&directory).unwrap();

        let error = inspect_tree(&root.join("source.app"))
            .expect_err("deep application bundle must be rejected");

        assert!(error.contains("directory depth limit"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundle_identity_rejects_oversized_info_plist() {
        let root = fixture_root("oversized-plist");
        let app = root.join("source.app");
        fixture_app(&app, "2.0.0", 1);
        let plist = fs::File::create(app.join("Contents/Info.plist")).unwrap();
        plist.set_len(MAX_INFO_PLIST_BYTES + 1).unwrap();

        let error = validate_bundle(&app).expect_err("oversized Info.plist must be rejected");

        assert!(error.contains("Info.plist is unavailable"));
        fs::remove_dir_all(root).unwrap();
    }
}
