use ring::digest::{Context, SHA256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

fn field(ctx: &mut Context, bytes: &[u8]) {
    ctx.update(bytes);
    ctx.update(&[0]);
}

fn finish(ctx: Context) -> String {
    ctx.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn contents(ctx: &mut Context, path: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if !meta.is_file() {
        return Err(io::Error::other(format!(
            "not a regular sync input: {}",
            path.display()
        )));
    }
    #[cfg(unix)]
    let mode = std::os::unix::fs::MetadataExt::mode(meta);
    #[cfg(not(unix))]
    let mode = if meta.permissions().readonly() {
        0o100444
    } else {
        0o100666
    };
    field(ctx, format!("{mode:#o}").as_bytes());
    let mut file = fs::File::open(path)?;
    let mut buf = [0; 32 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        ctx.update(&buf[..n]);
    }
}

pub(super) fn dirty_key(root: &Path, head: &str, changes: &[String]) -> io::Result<String> {
    let mut ctx = Context::new(&SHA256);
    field(&mut ctx, format!("git:{head}").as_bytes());
    for line in changes {
        let Some(name) = super::parse_git_status_path(line) else {
            continue;
        };
        field(&mut ctx, &line.as_bytes()[..2]);
        field(&mut ctx, name.as_bytes());
        let path = root.join(name);
        match fs::metadata(&path) {
            Ok(meta) => contents(&mut ctx, &path, &meta)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(format!("git-dirty:{}", finish(ctx)))
}

pub(super) fn tree_key(root: &Path) -> io::Result<String> {
    fn visit(ctx: &mut Context, root: &Path, dir: &Path) -> io::Result<()> {
        let mut entries = fs::read_dir(root.join(dir))?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = Vec::new();
        for entry in entries {
            let name = entry.file_name();
            let rel = dir.join(&name);
            let ty = entry.file_type()?;
            if ty.is_dir() {
                if ![".git", "target", "node_modules", "tests", "__pycache__"]
                    .iter()
                    .any(|&s| name == s)
                    && !(dir.iter().any(|s| s == "apps") && (name == "obj" || name == "bin"))
                {
                    dirs.push(rel);
                }
            } else if name != ".DS_Store" && name != ".gewy-workspace-sync-key" {
                let path = entry.path();
                let meta = fs::metadata(&path)?;
                if ty.is_symlink() && meta.is_dir() {
                    continue;
                }
                let label = rel
                    .to_str()
                    .ok_or_else(|| io::Error::other("non-UTF-8 workspace path"))?;
                field(ctx, label.as_bytes());
                contents(ctx, &path, &meta)?;
            }
        }
        // The persisted digest visits sorted files before descending into sorted subdirectories.
        for sub in dirs {
            visit(ctx, root, &sub)?;
        }
        Ok(())
    }
    let mut ctx = Context::new(&SHA256);
    visit(&mut ctx, root, Path::new(""))?;
    Ok(finish(ctx))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn persisted_digest_vectors_cover_order_exclusions_modes_and_deletions() {
        let root = std::env::temp_dir().join(format!("gewy-sync-vector-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("a")).unwrap();
        fs::create_dir_all(root.join("apps/demo/obj")).unwrap();
        fs::write(root.join("apps/demo/obj/build"), b"ignored").unwrap();
        for (name, bytes, mode) in [("z", "abc", 0o644), ("a/x", "def", 0o755)] {
            fs::write(root.join(name), bytes).unwrap();
            fs::set_permissions(root.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        assert_eq!(
            tree_key(&root).unwrap(),
            "2ed603b3dc9ba8eddf56cc2d44ec8122876c18a1f087d117bacc673744aae698"
        );
        let changes = ["R  old -> a/x".into(), " D missing".into()];
        assert_eq!(
            dirty_key(&root, "head", &changes).unwrap(),
            "git-dirty:fe36fe0ecf77c9c1f346766d580c57a9de10e3a5384df3ad59fa3c33512cf029"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
