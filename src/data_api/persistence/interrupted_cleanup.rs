use super::*;
use silvortex_bounded_io::process::{OutputLimits, run_command_output};
use std::collections::BTreeMap;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::process::ExitStatusExt;
use std::{env, process, sync::OnceLock, time::Duration};

static STOP: OnceLock<String> = OnceLock::new();

pub(super) fn checkpoint(point: &str) {
    if STOP.get().is_some_and(|stop| stop == point) {
        signal_hook::low_level::raise(libc::SIGKILL).unwrap();
    }
}

// Include directory identities and unexpected additions as well as file bytes.
type Tree = BTreeMap<PathBuf, (u64, u64, Option<Vec<u8>>)>;

fn record(path: &Path, stage: &Path, tree: &mut Tree) {
    if path == stage {
        return;
    }
    let meta = path.symlink_metadata().unwrap();
    let bytes = if meta.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            record(&entry.unwrap().path(), stage, tree);
        }
        None
    } else {
        assert!(meta.is_file());
        Some(fs::read(path).unwrap())
    };
    tree.insert(path.to_owned(), (meta.dev(), meta.ino(), bytes));
}

#[test]
fn expired_writer_resumes_interrupted_stage_cleanup() {
    const CHILD: &str = "GEWY_TEST_EXPIRED_STAGE";
    if let Ok(point) = env::var(CHILD) {
        assert_eq!(runtime_layout().state_root, env::current_dir().unwrap());
        STOP.set(point).unwrap();
        persist_latest_snapshot(&ApiSnapshot {
            kind: "single".into(),
            updated_unix_ms: 100,
            ..Default::default()
        })
        .unwrap();
        process::exit(78); // A zero-test harness run must not count as recovery.
    }

    let root = super::tests::temp_root("expired-kill");
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let history = root.join("history/api/v1");
    let latest = root.join("latest/api/v1/latest");
    fs::create_dir_all(&latest).unwrap();
    fs::write(latest.join("meta.json"), b"latest").unwrap();
    let entries = [300, 200, 50].map(|ts| {
        let dir = history.join(ts.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("meta.json"), ts.to_string()).unwrap();
        (ts, dir)
    });
    // Leave 50 foreign and point the index at the retained backfill's delta.
    write_history_index(&history, &entries[..2], 2, Some(200)).unwrap();
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(history.join("index.json")).unwrap()).unwrap();
    let delta = "history/api/v1/200/index-head-delta.json";
    assert_eq!(index["latest_protocol_catalog_delta_path"], delta);
    assert!(index["latest_protocol_catalog_delta"].is_object());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(root.join(delta)).unwrap()).unwrap(),
        index["latest_protocol_catalog_delta"]
    );

    let submit = |point: &str| {
        let output = run_command_output(
            process::Command::new(env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env_clear()
                .env("GEWY_STATE_HOME", &root)
                .env(CHILD, point)
                .current_dir(&root),
            None,
            Duration::from_secs(10),
            OutputLimits::new(8192, 8192),
            "expired snapshot publisher",
        )
        .unwrap();
        if point == "finish" {
            assert_eq!(output.status.code(), Some(78), "{point}: {output:?}");
        } else {
            assert_eq!(
                output.status.signal(),
                Some(libc::SIGKILL),
                "{point}: {output:?}"
            );
        }
    };
    // Include the publisher's private lock in the baseline regardless of the runner's umask.
    let lock = history.join(".gewyvern-writer-v1.lock");
    drop(silvortex_bounded_io::open_private_lock_file(&lock, Duration::from_secs(5)).unwrap());
    let stage = prepare_history_stage(&history).unwrap();
    let original = fs::File::open(&stage).unwrap();
    let snapshot = || {
        let mut tree = Tree::new();
        record(&root, &stage, &mut tree);
        tree
    };
    let before = snapshot();
    let payload = ["a", "b"].map(|name| stage.join(name));
    for path in &payload {
        fs::write(path, b"pending").unwrap();
    }
    let interrupt = |point| {
        submit(point);
        assert_eq!(snapshot(), before);
        assert_eq!(
            stage.metadata().unwrap().ino(),
            original.metadata().unwrap().ino()
        );
    };
    interrupt("payload");
    let marker = stage.join(STAGE_OWNER).symlink_metadata().unwrap();
    assert!(marker.is_file() && marker.len() == 0);
    assert_eq!(payload.iter().filter(|p| p.is_file()).count(), 1);

    interrupt("marker");
    assert!(fs::read_dir(&stage).unwrap().next().is_none());
    for _ in 0..2 {
        submit("finish");
        assert_eq!(
            stage.symlink_metadata().unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert_eq!(snapshot(), before);
    }
    fs::remove_dir_all(root).unwrap();
}
