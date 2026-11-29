use super::*;
use std::cell::Cell;
use std::os::unix::fs::MetadataExt;

pub(super) const PHASES: [&str; 5] = [
    "cut-seed",
    "cut-advance",
    "cut-old",
    "cut-candidate",
    "cut-drained",
];

#[derive(Clone, Copy)]
enum Cut {
    Closed,
    Half { full: u64 },
}

fn siblings(data: &Path) -> Vec<PathBuf> {
    fs::read_dir(data)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap() != "mosquitto.db")
        .collect()
}
fn snapshot(path: &Path) -> Value {
    let b = fs::read(path).unwrap();
    json!({"bytes":b.len(), "sha256":hash(&b)})
}
fn has_fd(pid: u32, file: &fs::Metadata) -> bool {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .any(|entry| match fs::metadata(entry.unwrap().path()) {
            Ok(m) => (m.dev(), m.ino()) == (file.dev(), file.ino()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => panic!("reading broker file descriptor: {e}"),
        })
}
fn tracer(pid: u32, cut: Cut) -> Process {
    // Only widen the time window of a real syscall, never change its result.
    let delay = match cut {
        Cut::Closed => "--inject=rename,renameat,renameat2:delay_enter=3s",
        Cut::Half { .. } => "--inject=write,writev,pwrite64:delay_exit=350ms",
    };
    let mut child = Process(
        Command::new("/usr/bin/strace")
            .args([
                "-qq",
                "-o",
                "/dev/null",
                "-e",
                "trace=write,writev,pwrite64,rename,renameat,renameat2",
                "-e",
                "raw=write,writev,pwrite64",
                delay,
                "-p",
                &pid.to_string(),
            ])
            .spawn()
            .unwrap(),
    );
    let status = format!("/proc/{pid}/status");
    until(|| {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "checkpoint trace failed"
        );
        fs::read_to_string(&status)
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("TracerPid:"))
            .any(|s| s.trim().parse::<u32>().unwrap() == child.0.id())
    });
    child
}
fn branch(root: &Path, cut: Cut) -> u64 {
    let dir = configure_with(root, "max_inflight_messages 1\n");
    let data = dir.join("database");
    database(&data);
    assert_eq!(
        broker(&dir, &data, "cut-seed", private_peer::Stop::Graceful),
        0
    );
    let published = data.join("mosquitto.db");
    let old = snapshot(&published);
    let inode = fs::metadata(&published).unwrap().ino();
    assert!(siblings(&data).is_empty());
    let owner = Cell::new(0);
    let mut trace = None;
    let mut prepare = |pid| {
        trace = Some(tracer(pid, cut));
        owner.set(pid);
    };
    let mut seen = None;
    let mut inspect = || {
        until(|| {
            let files = siblings(&data);
            let [path] = &files[..] else {
                assert!(files.is_empty());
                return false;
            };
            let m = fs::metadata(path).unwrap();
            let open = has_fd(owner.get(), &m);
            let hit = match cut {
                Cut::Closed => !open && m.len() > 2 * 96 * 1024,
                Cut::Half { full } => {
                    open && (full * 45 / 100..=full * 55 / 100).contains(&m.len())
                }
            };
            if hit {
                seen = Some((path.clone(), snapshot(path), open));
            }
            hit
        });
        assert_eq!(snapshot(&published), old);
        assert_eq!(fs::metadata(&published).unwrap().ino(), inode);
    };
    let exit = broker(
        &dir,
        &data,
        "cut-advance",
        private_peer::Stop::Kill {
            prepare: Some(&mut prepare),
            send_usr1: true,
            before_kill: &mut inspect,
        },
    );
    assert_eq!(exit, 137);
    drop(trace);
    let (temp, at_kill, was_open) = seen.unwrap();
    assert_eq!(snapshot(&temp), at_kill, "missed interruption window");
    assert_eq!(snapshot(&published), old);
    assert_eq!(fs::metadata(&published).unwrap().ino(), inode);
    let size = at_kill["bytes"].as_u64().unwrap();
    assert_ne!(at_kill["sha256"], old["sha256"]);
    if matches!(cut, Cut::Closed) {
        // Validate the closed candidate as a database without touching the interrupted directory.
        let control = dir.join("candidate-copy");
        database(&control);
        let db = control.join("mosquitto.db");
        fs::copy(&temp, &db).unwrap();
        chown(&db, Some(1883), Some(1883)).unwrap();
        assert_eq!(snapshot(&db), at_kill);
        assert_eq!(
            broker(
                &dir,
                &control,
                "cut-candidate",
                private_peer::Stop::Graceful
            ),
            0
        );
    }
    assert_eq!(snapshot(&temp), at_kill);
    assert_eq!(
        broker(&dir, &data, "cut-old", private_peer::Stop::Graceful),
        0
    );
    let leftovers = siblings(&data).len();
    assert_eq!(leftovers, 0, "orphan after the first recovery save");
    let drained = snapshot(&published);
    assert_ne!(drained, old);
    assert_eq!(
        broker(&dir, &data, "cut-drained", private_peer::Stop::Graceful),
        0
    );
    let final_leftovers = siblings(&data).len();
    assert_eq!(final_leftovers, 0, "orphan after the second save");
    let proof = json!({"exit":exit,"old_at_start_before_and_after_kill":old,
        "temp_name":temp.file_name().unwrap().to_str().unwrap(),
        "temp_at_and_after_kill":at_kill, "broker_had_temp_fd":was_open,
        "drained_checkpoint":drained,"temporary_files_after_recovery_save":leftovers,
        "temporary_files_after_final_save":final_leftovers});
    fs::write(
        dir.join("interruption.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    size
}

#[test]
#[ignore = "Linux root/BPF/strace, pinned Mosquitto, GEWY_MQ_OUT=fresh absolute directory"]
fn production_cli_mqtt_checkpoint_cut() {
    let root = out();
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    let full = branch(&root.join("before-replace"), Cut::Closed);
    branch(&root.join("half-write"), Cut::Half { full });
}
