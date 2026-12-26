use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const APPLY: Options = Options {
    apply: true,
    include_release: false,
};

struct Checkout(PathBuf);

impl Checkout {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "gewyvern-cache-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let repo = Self(root.canonicalize().unwrap());
        repo.git(&["init", "-q"]);
        repo.file(".gitignore", "/target/\n");
        repo.file("target/CACHEDIR.TAG", TAG);
        repo.profile("debug");
        repo.profile("lean");
        repo
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(&self.0)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn file(&self, name: &str, data: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn profile(&self, name: &str) {
        self.file(&format!("target/{name}/.cargo-lock"), "");
        for part in INTERMEDIATES {
            self.file(&format!("target/{name}/{part}/marker"), "cache");
        }
    }

    fn refused(&self) {
        assert!(trim(&self.0, APPLY).is_err());
        for part in INTERMEDIATES {
            assert!(self.0.join(format!("target/debug/{part}/marker")).exists());
        }
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn default_is_preview_and_only_a_single_explicit_apply_can_remove_files() {
    let parse = |args: &[&str]| Options::parse(args.iter().map(|s| s.to_string()));
    assert_eq!(parse(&[]).unwrap(), Options::default());
    assert_eq!(parse(&["--apply"]).unwrap(), APPLY);
    assert!(!parse(&["--include-release", "--dry-run"]).unwrap().apply);
    for args in [
        &["--apply", "--dry-run"][..],
        &["--apply", "--apply"],
        &["--include-release", "--include-release"],
        &["--target-dir", "../other"],
        &["lean"],
    ] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}

#[test]
fn trim_retains_linked_binaries_published_bundles_proofs_and_other_targets() {
    let repo = Checkout::new();
    for profile in [
        "release",
        "wasm32-unknown-unknown/playground",
        "wasm32-unknown-unknown/debug",
        "aarch64-unknown-none/lean",
        "other/lean",
    ] {
        repo.profile(profile);
    }
    let preserve = [
        "target/debug/examples/demo",
        "target/lean/gewyvern",
        "target/release/gewyvern",
        "target/wasm32-unknown-unknown/playground/gewylang_playground.wasm",
        "target/dev-workflow/desktop/publish/app",
        "target/validation/run/summary.json",
        "target/package/old/target/debug/deps/local",
        "artifacts/Leserpent.app/file",
        "target/doc/index.html",
        "target/tmp/trace",
        "apps/demo/bin/fixture",
    ];
    for path in preserve {
        repo.file(path, "keep");
    }
    let bin = repo.0.join("target/debug/gewyvern");
    fs::hard_link(repo.0.join("target/debug/deps/marker"), &bin).unwrap();
    trim(&repo.0, Options::default()).unwrap();
    assert!(repo.0.join("target/debug/deps/marker").exists());

    trim(&repo.0, APPLY).unwrap();
    for profile in [
        "debug",
        "lean",
        "wasm32-unknown-unknown/debug",
        "aarch64-unknown-none/lean",
    ] {
        for part in INTERMEDIATES {
            assert!(!repo.0.join(format!("target/{profile}/{part}")).exists());
        }
    }
    for profile in ["release", "wasm32-unknown-unknown/playground"] {
        assert!(
            repo.0
                .join(format!("target/{profile}/deps/marker"))
                .exists()
        );
    }
    let full = Options {
        include_release: true,
        ..APPLY
    };
    trim(&repo.0, full).unwrap();
    trim(&repo.0, full).unwrap();
    assert!(!repo.0.join("target/release/deps").exists());
    assert!(
        !repo
            .0
            .join("target/wasm32-unknown-unknown/playground/build")
            .exists()
    );
    assert!(repo.0.join("target/other/lean/deps/marker").exists());
    assert_eq!(fs::read_to_string(bin).unwrap(), "cache");
    for path in preserve {
        assert_eq!(fs::read_to_string(repo.0.join(path)).unwrap(), "keep");
    }
}

#[test]
fn non_cache_unignored_and_tracked_paths_refuse_the_complete_plan() {
    let repo = Checkout::new();
    repo.file("target/CACHEDIR.TAG", "unrelated");
    repo.refused();
    repo.file("target/CACHEDIR.TAG", TAG);
    repo.file(".gitignore", "!/target/\n");
    repo.refused();
    repo.file(".gitignore", "/target/\n");
    repo.git(&["add", "-f", "--", "target/lean/deps/marker"]);
    repo.refused();
}

#[test]
fn a_nested_checkout_at_any_level_rejects_the_whole_plan() {
    let repo = Checkout::new();
    repo.profile("aarch64-unknown-none/lean");
    for path in [
        "target",
        "target/lean",
        "target/aarch64-unknown-none",
        "target/aarch64-unknown-none/lean",
        "target/lean/deps",
        "target/lean/incremental/test",
    ] {
        let marker = format!("{path}/.git");
        repo.file(&marker, "worktree");
        repo.refused();
        fs::remove_file(repo.0.join(marker)).unwrap();
    }
    trim(&repo.0, APPLY).unwrap();
    assert!(!repo.0.join("target/debug/deps").exists());
}

#[test]
fn busy_or_unidentified_later_profile_does_not_remove_an_earlier_profile() {
    let repo = Checkout::new();
    for name in LOCKS {
        let file = repo.0.join("target/lean").join(name);
        let lock = File::create(file).unwrap();
        lock.try_lock().unwrap();
        repo.refused();
    }
    fs::remove_file(repo.0.join("target/lean/.cargo-lock")).unwrap();
    repo.refused();
}

#[cfg(unix)]
#[test]
fn symlinked_profile_ancestors_nested_links_and_symlinked_locks_are_never_trimmed() {
    use std::os::unix::fs::symlink;
    let repo = Checkout::new();
    repo.file("outside/keep", "untouched");
    for name in [
        "target/wasm32-unknown-unknown",
        "target/lean/deps/link",
        "target/lean/.cargo-build-lock",
    ] {
        let link = repo.0.join(name);
        symlink(repo.0.join("outside"), &link).unwrap();
        repo.refused();
        fs::remove_file(link).unwrap();
    }
    assert_eq!(
        fs::read_to_string(repo.0.join("outside/keep")).unwrap(),
        "untouched"
    );
}
