//! Checkout-local compiler intermediates only. Never take the target path
//! from the caller's Cargo configuration, or remove an entire profile.
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(test)]
mod tests;

const INTERMEDIATES: [&str; 4] = [".fingerprint", "build", "deps", "incremental"];
const TARGETS: [&str; 3] = ["", "wasm32-unknown-unknown", "aarch64-unknown-none"];
const LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];
const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Options {
    pub apply: bool,
    include_release: bool,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut mode = None;
        let mut include_release = false;
        for arg in args {
            match arg.as_str() {
                "--apply" | "--dry-run" if mode.is_none() => mode = Some(arg == "--apply"),
                "--include-release" if !include_release => include_release = true,
                _ => return Err("expected cache [--dry-run|--apply] [--include-release]".into()),
            }
        }
        Ok(Self {
            apply: mode.unwrap_or(false),
            include_release,
        })
    }
}

pub(super) fn run(root: &Path, options: Options) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if options.apply
        && !std::env::current_dir()
            .and_then(fs::canonicalize)
            .map_err(|e| e.to_string())?
            .starts_with(&root)
    {
        return Err("run cache --apply inside the checkout that built this tool".into());
    }
    trim(&root, options).map_err(|e| format!("local Cargo cache: {e}"))
}

// Validate each component before descending, including cross-target parents.
fn directory(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() && path.canonicalize()? == path => {
            match path.join(".git").symlink_metadata() {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
                Err(e) => Err(e),
                Ok(_) => Err(Error::other(format!("nested checkout: {}", path.display()))),
            }
        }
        Ok(_) => Err(Error::other(format!(
            "not a physical directory: {}",
            path.display()
        ))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn check_checkout(root: &Path, target: &Path) -> io::Result<()> {
    let marker = target.join("CACHEDIR.TAG");
    let meta = marker.symlink_metadata()?;
    if !meta.is_file()
        || meta.len() > 4096
        || fs::read_to_string(marker)?.lines().next() != Some(TAG)
    {
        return Err(Error::other("not a marked Cargo cache"));
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(args)
            .output()
    };
    if !root.join(".git").try_exists()?
        || !git(&["check-ignore", "-q", "--", "target"])?
            .status
            .success()
    {
        return Err(Error::other("target must be ignored in this Git checkout"));
    }
    let tracked = git(&["ls-files", "-z", "--", "target"])?;
    if !tracked.status.success() || !tracked.stdout.is_empty() {
        return Err(Error::other(
            "cannot confirm target is free of tracked files",
        ));
    }
    Ok(())
}

fn lock_profile(profile: &Path, locks: &mut Vec<File>) -> io::Result<()> {
    for name in LOCKS {
        let path = profile.join(name);
        match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound && name != ".cargo-lock" => continue,
            Err(e) => return Err(e),
            Ok(m) if m.is_file() => (),
            Ok(_) => return Err(Error::other(format!("invalid lock: {}", path.display()))),
        }
        let lock = File::open(&path)?;
        lock.try_lock().map_err(|e| {
            Error::other(format!(
                "cannot lock {} (stop builds before cleanup): {e}",
                path.display()
            ))
        })?;
        locks.push(lock);
    }
    Ok(())
}

fn logical_bytes(dir: &Path) -> io::Result<u64> {
    let mut bytes = 0u64;
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let meta = item.metadata()?;
            if item.file_name() == ".git" || !(meta.is_file() || meta.is_dir()) {
                return Err(Error::other(format!(
                    "unexpected entry: {}",
                    item.path().display()
                )));
            }
            if meta.is_dir() {
                dirs.push(item.path());
            } else {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    Ok(bytes)
}

fn trim(root: &Path, options: Options) -> io::Result<()> {
    let target = root.join("target");
    if !directory(&target)? {
        println!("No checkout-local target directory.");
        return Ok(());
    }
    check_checkout(root, &target)?;
    let mut locks = Vec::new();
    let mut plan: Vec<(PathBuf, u64)> = Vec::new();
    for triple in TARGETS {
        let parent = target.join(triple);
        if !directory(&parent)? {
            continue;
        }
        for name in ["debug", "lean", "release", "playground"] {
            if !options.include_release && matches!(name, "release" | "playground") {
                continue;
            }
            let profile = parent.join(name);
            if !directory(&profile)? {
                continue;
            }
            let mut locked = false;
            for part in INTERMEDIATES {
                let dir = profile.join(part);
                if directory(&dir)? {
                    if !locked {
                        lock_profile(&profile, &mut locks)?;
                        locked = true;
                    }
                    let size = logical_bytes(&dir)?;
                    plan.push((dir, size));
                }
            }
        }
    }

    // Validate the full plan before removing anything. Keep all locks alive
    // through removal; published outputs can be hard links into deps/.
    let mut total = 0u64;
    for (dir, size) in &plan {
        total = total.saturating_add(*size);
        println!("{:>12}  {}", size, dir.display());
    }
    println!(
        "{} cache directories, {total} logical bytes (actual disk savings may differ)",
        plan.len()
    );
    if !options.apply {
        println!("Preview only. Stop builds, then repeat with --apply to trim these directories.");
        return Ok(());
    }
    check_checkout(root, &target)?;
    for (dir, _) in plan {
        if directory(&dir)? {
            fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}
