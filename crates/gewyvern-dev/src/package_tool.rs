//! Build-host helpers; not installed in the Linux payload.
use ring::digest::{Context, SHA256};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

const BINARIES: &[&str] = &[
    "gewyvern",
    "gewyvern_socket_send",
    "gewyc",
    "gewyvern_ebpf_helper",
    "gewyvern_ebpf_provision",
];
const EXECUTABLES: &[&str] = &[
    "usr/bin/gewyvern",
    "usr/bin/gewyvern_socket_send",
    "usr/bin/gewyc",
    "usr/libexec/gewyvern-ebpf-helper",
    "usr/sbin/gewyvern-ebpf-provision",
];

pub(super) fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match (arg(0), args.len()) {
        (Some("path"), 1) => println!("{}", env::current_exe()?.display()),
        (Some("now"), 1) => {
            let mut ts = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: the output is a writable timespec.
            if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            println!("{}.{:09}", ts.tv_sec, ts.tv_nsec);
        }
        (Some("elapsed"), 3) => {
            println!("{:.3}", args[2].parse::<f64>()? - args[1].parse::<f64>()?)
        }
        (Some("mtime"), 2) => println!("{}", fs::metadata(&args[1])?.mtime()),
        (Some("render"), 3) => {
            let mut text = fs::read_to_string(&args[1])?;
            for (key, value) in env::vars_os() {
                if let Some(name) = key.to_str().and_then(|k| k.strip_prefix("GEWY_TEMPLATE_")) {
                    text = text.replace(
                        &format!("@{name}@"),
                        value.to_str().ok_or("non-UTF-8 template value")?,
                    );
                }
            }
            fs::write(&args[2], text)?;
        }
        (Some("normalize"), 3) => normalize(Path::new(&args[1]), args[2].parse()?)?,
        (Some("cache-key"), 10) => println!(
            "{}",
            cache_key(Path::new(&args[1]), Path::new(&args[2]), &args[3..])?
        ),
        _ => return Err("invalid internal package tool arguments".into()),
    }
    Ok(())
}

fn entries(root: &Path) -> io::Result<Vec<PathBuf>> {
    fn visit(path: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        let ty = fs::symlink_metadata(path)?.file_type();
        if ty.is_dir() {
            for child in fs::read_dir(path)? {
                visit(&child?.path(), out)?;
            }
        } else if !ty.is_file() {
            return Err(io::Error::other(format!(
                "package input must be a regular file or directory, not a symlink or special file: {}",
                path.display()
            )));
        }
        out.push(path.to_owned());
        Ok(())
    }
    let mut out = Vec::new();
    visit(root, &mut out)?;
    Ok(out)
}

fn normalize(root: &Path, epoch: u64) -> io::Result<()> {
    let t = UNIX_EPOCH
        .checked_add(Duration::from_secs(epoch))
        .ok_or_else(|| io::Error::other("invalid package epoch"))?;
    let times = fs::FileTimes::new().set_accessed(t).set_modified(t);
    for path in entries(root)? {
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        let executable = EXECUTABLES.iter().any(|&exe| path == root.join(exe));
        let mode = if file.metadata()?.is_dir() || executable {
            0o755
        } else {
            0o644
        };
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.set_times(times)?;
    }
    Ok(())
}

fn cache_key(root: &Path, bin: &Path, values: &[String]) -> io::Result<String> {
    let mut ctx = Context::new(&SHA256);
    for val in values {
        ctx.update(val.as_bytes());
        ctx.update(&[0]);
    }
    let mut files: Vec<_> = BINARIES.iter().map(|name| bin.join(name)).collect();
    files.extend(
        [
            "Cargo.toml",
            "README.md",
            "LICENSE",
            "docs/fixtures/gewyvern.toml.example",
            "packaging/ebpf-helper.conf.example",
            "packaging/gewyvern-ebpf-validation.sudoers.example",
            "packaging/deb/control.in",
            "packaging/rpm/gewyvern.spec.in",
            "scripts/packaging/build_packages.sh",
            "crates/gewyvern-dev/src/package_tool.rs",
        ]
        .map(|name| root.join(name)),
    );
    for name in ["dsl", "protocols", "docs"] {
        let mut paths = entries(&root.join(name))?;
        paths.sort();
        files.extend(paths.into_iter().filter(|path| path.is_file()));
    }
    let mut buf = [0; 32 * 1024];
    for path in files {
        let mut f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        let meta = f.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other(format!(
                "not a regular package input: {}",
                path.display()
            )));
        }
        ctx.update(
            path.strip_prefix(root)
                .unwrap_or(&path)
                .as_os_str()
                .as_encoded_bytes(),
        );
        ctx.update(&[0]);
        ctx.update(format!("{:#o}", meta.mode()).as_bytes());
        ctx.update(&[0]);
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            ctx.update(&buf[..n]);
        }
    }
    Ok(super::hex(ctx.finish().as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_normalizes_metadata_and_rejects_links_without_following_them() {
        let root = env::temp_dir().join(format!("gewy-stage-vector-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("usr/bin")).unwrap();
        fs::write(root.join("usr/bin/gewyvern"), "binary").unwrap();
        fs::write(root.join("notice"), "notice").unwrap();
        normalize(&root, 123456789).unwrap();
        for (name, mode) in [
            ("", 0o755),
            ("usr/bin", 0o755),
            ("usr/bin/gewyvern", 0o755),
            ("notice", 0o644),
        ] {
            let meta = fs::metadata(root.join(name)).unwrap();
            assert_eq!((meta.mode() & 0o777, meta.mtime()), (mode, 123456789));
        }
        std::os::unix::fs::symlink("notice", root.join("link")).unwrap();
        assert!(normalize(&root, 42).is_err());
        assert_eq!(
            fs::metadata(root.join("notice")).unwrap().mtime(),
            123456789
        );
        fs::remove_dir_all(root).unwrap();
    }
}
